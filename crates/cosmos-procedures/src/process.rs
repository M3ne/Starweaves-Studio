use std::{
    collections::{BTreeMap, VecDeque},
    ffi::OsString,
    fmt, fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, ExitStatus, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, SyncSender, TrySendError},
        Arc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use crate::ipc::{
    self, BridgeError, BridgeFrame, CallbackId, CallbackOutcome, HandshakeRequest, HostEnvelope,
    HostMessage, HostRequest, HostResponse, RequestId, ResponseOutcome, ServiceEnvelope,
    ServiceMessage, SessionPolicy,
};

const READER_QUEUE_CAPACITY: usize = 32;
const WRITER_QUEUE_CAPACITY: usize = 1;
const MAX_STDERR_TAIL_BYTES: usize = 64 * 1024;
const MAX_VERSION_OUTPUT_BYTES: usize = 4096;
const CHILD_POLL_INTERVAL: Duration = Duration::from_millis(10);
const THREAD_DRAIN_TIMEOUT: Duration = Duration::from_millis(250);
static SESSION_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RubyRuntimeVersion {
    pub major: u16,
    pub minor: u16,
}

impl fmt::Display for RubyRuntimeVersion {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}.{}", self.major, self.minor)
    }
}

#[derive(Clone, Debug)]
pub struct BridgeConfig {
    pub ruby_executable: PathBuf,
    pub service_entrypoint: PathBuf,
    pub required_runtime: RubyRuntimeVersion,
    pub project_root: PathBuf,
    pub allowed_libraries: Vec<PathBuf>,
    pub read_roots: Vec<PathBuf>,
    pub write_roots: Vec<PathBuf>,
    pub environment: BTreeMap<String, String>,
    pub runtime_probe_timeout: Duration,
    pub startup_timeout: Duration,
    pub io_timeout: Duration,
    pub shutdown_timeout: Duration,
}

#[derive(Debug)]
pub enum BridgeProcessError {
    InvalidConfiguration(String),
    RuntimeProbeFailed(String),
    RuntimeVersionMismatch {
        expected: RubyRuntimeVersion,
        actual: String,
    },
    SpawnFailed(String),
    Io(String),
    Protocol(String),
    TimedOut(&'static str),
    ChildExited {
        status: String,
        stderr: String,
    },
    ReaderQueueSaturated,
    InputQueueSaturated,
    RequestIdExhausted,
    RunIdExhausted,
    ExtensionNotAllowlisted(String),
    AlreadyRunning,
    NotRunning,
    ServiceRejected(BridgeError),
}

impl fmt::Display for BridgeProcessError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidConfiguration(message) => {
                write!(formatter, "invalid Ruby bridge configuration: {message}")
            }
            Self::RuntimeProbeFailed(message) => {
                write!(formatter, "Ruby runtime version check failed: {message}")
            }
            Self::RuntimeVersionMismatch { expected, actual } => write!(
                formatter,
                "Ruby runtime version mismatch: expected {expected}, found {actual}"
            ),
            Self::SpawnFailed(message) => {
                write!(formatter, "could not start Ruby bridge: {message}")
            }
            Self::Io(message) => write!(formatter, "Ruby bridge I/O failed: {message}"),
            Self::Protocol(message) => write!(formatter, "Ruby bridge protocol failed: {message}"),
            Self::TimedOut(operation) => {
                write!(formatter, "Ruby bridge timed out during {operation}")
            }
            Self::ChildExited { status, stderr } => {
                write!(formatter, "Ruby bridge exited with {status}: {stderr}")
            }
            Self::ReaderQueueSaturated => {
                formatter.write_str("Ruby bridge output queue reached its bounded capacity")
            }
            Self::InputQueueSaturated => {
                formatter.write_str("Ruby bridge input queue reached its bounded capacity")
            }
            Self::RequestIdExhausted => {
                formatter.write_str("Ruby bridge request IDs are exhausted")
            }
            Self::RunIdExhausted => formatter.write_str("Ruby bridge run IDs are exhausted"),
            Self::ExtensionNotAllowlisted(class_name) => {
                write!(
                    formatter,
                    "Ruby extension class {class_name:?} is not allowlisted"
                )
            }
            Self::AlreadyRunning => formatter.write_str("Ruby bridge is already running"),
            Self::NotRunning => formatter.write_str("Ruby bridge is not running"),
            Self::ServiceRejected(error) => {
                write!(
                    formatter,
                    "Ruby bridge rejected the request: {}",
                    error.message
                )
            }
        }
    }
}

impl std::error::Error for BridgeProcessError {}

#[derive(Debug)]
struct ValidatedConfig {
    ruby_executable: PathBuf,
    service_entrypoint: PathBuf,
    required_runtime: RubyRuntimeVersion,
    project_root: PathBuf,
    session_policy: SessionPolicy,
    environment: BTreeMap<OsString, OsString>,
    runtime_probe_timeout: Duration,
    startup_timeout: Duration,
    io_timeout: Duration,
    shutdown_timeout: Duration,
}

impl BridgeConfig {
    fn validate(&self) -> Result<ValidatedConfig, BridgeProcessError> {
        if self.runtime_probe_timeout.is_zero()
            || self.startup_timeout.is_zero()
            || self.io_timeout.is_zero()
            || self.shutdown_timeout.is_zero()
        {
            return Err(BridgeProcessError::InvalidConfiguration(
                "all process timeouts must be greater than zero".to_owned(),
            ));
        }

        let project_root = canonical_directory(&self.project_root, "project root")?;
        let ruby_executable = canonical_file(&self.ruby_executable, "Ruby executable")?;
        let service_entrypoint = canonical_file(&self.service_entrypoint, "bridge entrypoint")?;
        if ruby_executable.starts_with(&project_root) {
            return Err(BridgeProcessError::InvalidConfiguration(
                "Ruby executable must not be supplied from the project root".to_owned(),
            ));
        }
        if service_entrypoint.starts_with(&project_root) {
            return Err(BridgeProcessError::InvalidConfiguration(
                "bridge entrypoint must not be supplied from the project root".to_owned(),
            ));
        }

        let allowed_libraries = canonical_paths_under_root(
            &self.allowed_libraries,
            &project_root,
            "allowed library",
            PathKind::FileOrDirectory,
        )?;
        let read_roots = canonical_paths_under_root(
            &self.read_roots,
            &project_root,
            "read root",
            PathKind::Directory,
        )?;
        let write_roots = canonical_paths_under_root(
            &self.write_roots,
            &project_root,
            "write root",
            PathKind::Directory,
        )?;

        let mut environment = BTreeMap::new();
        for (key, value) in &self.environment {
            if key.is_empty() || key.contains('=') || key.contains('\0') || value.contains('\0') {
                return Err(BridgeProcessError::InvalidConfiguration(format!(
                    "invalid environment variable name or value for {key:?}"
                )));
            }
            if key.eq_ignore_ascii_case("RUBYOPT") || key.eq_ignore_ascii_case("RUBYLIB") {
                return Err(BridgeProcessError::InvalidConfiguration(format!(
                    "environment variable {key} cannot be set for the bridge"
                )));
            }
            environment.insert(OsString::from(key), OsString::from(value));
        }

        Ok(ValidatedConfig {
            ruby_executable,
            service_entrypoint,
            required_runtime: self.required_runtime,
            session_policy: SessionPolicy {
                project_root: ".".to_owned(),
                allowed_libraries,
                read_roots,
                write_roots,
            },
            project_root,
            environment,
            runtime_probe_timeout: self.runtime_probe_timeout,
            startup_timeout: self.startup_timeout,
            io_timeout: self.io_timeout,
            shutdown_timeout: self.shutdown_timeout,
        })
    }
}

fn canonical_file(path: &Path, description: &str) -> Result<PathBuf, BridgeProcessError> {
    if !path.is_absolute() {
        return Err(BridgeProcessError::InvalidConfiguration(format!(
            "{description} path must be absolute: {}",
            path.display()
        )));
    }
    let canonical = path.canonicalize().map_err(|error| {
        BridgeProcessError::InvalidConfiguration(format!(
            "cannot resolve {description} {}: {error}",
            path.display()
        ))
    })?;
    let metadata = fs::metadata(&canonical).map_err(|error| {
        BridgeProcessError::InvalidConfiguration(format!(
            "cannot inspect {description} {}: {error}",
            canonical.display()
        ))
    })?;
    if !metadata.is_file() {
        return Err(BridgeProcessError::InvalidConfiguration(format!(
            "{description} is not a regular file: {}",
            canonical.display()
        )));
    }
    Ok(canonical)
}

fn canonical_directory(path: &Path, description: &str) -> Result<PathBuf, BridgeProcessError> {
    if !path.is_absolute() {
        return Err(BridgeProcessError::InvalidConfiguration(format!(
            "{description} path must be absolute: {}",
            path.display()
        )));
    }
    let canonical = path.canonicalize().map_err(|error| {
        BridgeProcessError::InvalidConfiguration(format!(
            "cannot resolve {description} {}: {error}",
            path.display()
        ))
    })?;
    let metadata = fs::metadata(&canonical).map_err(|error| {
        BridgeProcessError::InvalidConfiguration(format!(
            "cannot inspect {description} {}: {error}",
            canonical.display()
        ))
    })?;
    if !metadata.is_dir() {
        return Err(BridgeProcessError::InvalidConfiguration(format!(
            "{description} is not a directory: {}",
            canonical.display()
        )));
    }
    Ok(canonical)
}

#[derive(Clone, Copy)]
enum PathKind {
    Directory,
    FileOrDirectory,
}

fn canonical_paths_under_root(
    paths: &[PathBuf],
    project_root: &Path,
    description: &str,
    kind: PathKind,
) -> Result<Vec<String>, BridgeProcessError> {
    let mut result = Vec::with_capacity(paths.len());
    for path in paths {
        if !path.is_absolute() {
            return Err(BridgeProcessError::InvalidConfiguration(format!(
                "{description} path must be absolute: {}",
                path.display()
            )));
        }
        let canonical = path.canonicalize().map_err(|error| {
            BridgeProcessError::InvalidConfiguration(format!(
                "cannot resolve {description} {}: {error}",
                path.display()
            ))
        })?;
        let metadata = fs::metadata(&canonical).map_err(|error| {
            BridgeProcessError::InvalidConfiguration(format!(
                "cannot inspect {description} {}: {error}",
                canonical.display()
            ))
        })?;
        let correct_kind = match kind {
            PathKind::Directory => metadata.is_dir(),
            PathKind::FileOrDirectory => metadata.is_file() || metadata.is_dir(),
        };
        if !correct_kind {
            return Err(BridgeProcessError::InvalidConfiguration(format!(
                "{description} has an unsupported file type: {}",
                canonical.display()
            )));
        }
        let relative = canonical.strip_prefix(project_root).map_err(|_| {
            BridgeProcessError::InvalidConfiguration(format!(
                "{description} escapes the project root: {}",
                canonical.display()
            ))
        })?;
        let relative = relative.to_str().ok_or_else(|| {
            BridgeProcessError::InvalidConfiguration(format!(
                "{description} path is not valid UTF-8: {}",
                canonical.display()
            ))
        })?;
        let relative = if relative.is_empty() {
            ".".to_owned()
        } else {
            relative.replace('\\', "/")
        };
        result.push(relative);
    }
    result.sort();
    result.dedup();
    Ok(result)
}

fn probe_runtime(config: &ValidatedConfig) -> Result<String, BridgeProcessError> {
    let mut command = Command::new(&config.ruby_executable);
    command
        .arg("--version")
        .env_clear()
        .envs(&config.environment)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|error| {
        BridgeProcessError::SpawnFailed(format!(
            "cannot run {} --version: {error}",
            config.ruby_executable.display()
        ))
    })?;
    let stdout = match child.stdout.take() {
        Some(stdout) => stdout,
        None => {
            let _ = terminate_child(&mut child);
            return Err(BridgeProcessError::RuntimeProbeFailed(
                "version stdout was not piped".to_owned(),
            ));
        }
    };
    let stderr = match child.stderr.take() {
        Some(stderr) => stderr,
        None => {
            let _ = terminate_child(&mut child);
            return Err(BridgeProcessError::RuntimeProbeFailed(
                "version stderr was not piped".to_owned(),
            ));
        }
    };
    let stdout_reader =
        match spawn_capture_thread(stdout, MAX_VERSION_OUTPUT_BYTES, "ruby-version-stdout") {
            Ok(reader) => reader,
            Err(error) => {
                let _ = terminate_child(&mut child);
                return Err(error);
            }
        };
    let stderr_reader =
        match spawn_capture_thread(stderr, MAX_VERSION_OUTPUT_BYTES, "ruby-version-stderr") {
            Ok(reader) => reader,
            Err(error) => {
                let _ = terminate_child(&mut child);
                let _ = stdout_reader.join();
                return Err(error);
            }
        };

    let deadline = Instant::now() + config.runtime_probe_timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(error) => {
                let _ = terminate_child(&mut child);
                let _ = stdout_reader.join();
                let _ = stderr_reader.join();
                return Err(BridgeProcessError::RuntimeProbeFailed(format!(
                    "cannot check Ruby version process: {error}"
                )));
            }
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            let _ = stdout_reader.join();
            let _ = stderr_reader.join();
            return Err(BridgeProcessError::TimedOut("Ruby runtime version check"));
        }
        thread::sleep(CHILD_POLL_INTERVAL);
    };

    let stdout = stdout_reader
        .join()
        .map_err(|_| {
            BridgeProcessError::RuntimeProbeFailed("version stdout reader panicked".into())
        })?
        .map_err(|error| BridgeProcessError::RuntimeProbeFailed(error.to_string()))?;
    let stderr = stderr_reader
        .join()
        .map_err(|_| {
            BridgeProcessError::RuntimeProbeFailed("version stderr reader panicked".into())
        })?
        .map_err(|error| BridgeProcessError::RuntimeProbeFailed(error.to_string()))?;
    let output = format!(
        "{}{}",
        String::from_utf8_lossy(&stdout),
        String::from_utf8_lossy(&stderr)
    );
    if !status.success() {
        return Err(BridgeProcessError::RuntimeProbeFailed(format!(
            "process exited with {status}: {}",
            output.trim()
        )));
    }
    Ok(output)
}

fn spawn_capture_thread<R>(
    mut reader: R,
    limit: usize,
    name: &'static str,
) -> Result<JoinHandle<io::Result<Vec<u8>>>, BridgeProcessError>
where
    R: Read + Send + 'static,
{
    thread::Builder::new()
        .name(name.to_owned())
        .spawn(move || {
            let mut captured = Vec::with_capacity(limit);
            let mut buffer = [0; 4096];
            loop {
                let count = reader.read(&mut buffer)?;
                if count == 0 {
                    return Ok(captured);
                }
                let remaining = limit.saturating_sub(captured.len());
                captured.extend_from_slice(&buffer[..count.min(remaining)]);
            }
        })
        .map_err(|error| BridgeProcessError::RuntimeProbeFailed(error.to_string()))
}

fn parse_runtime_version(output: &str) -> Option<RubyRuntimeVersion> {
    let mut parts = output.split_whitespace();
    if !parts.next()?.eq_ignore_ascii_case("ruby") {
        return None;
    }
    parse_version_token(parts.next()?)
}

fn parse_reported_runtime_version(output: &str) -> Option<RubyRuntimeVersion> {
    let version = output.strip_prefix("ruby ").unwrap_or(output);
    parse_version_token(version)
}

fn parse_version_token(token: &str) -> Option<RubyRuntimeVersion> {
    let mut components = token.split('.');
    let major = components.next()?.parse().ok()?;
    let minor_text = components.next()?;
    let minor_digits = minor_text
        .chars()
        .take_while(char::is_ascii_digit)
        .collect::<String>();
    let minor = minor_digits.parse().ok()?;
    Some(RubyRuntimeVersion { major, minor })
}

struct WriterCommand {
    bytes: Vec<u8>,
    completion: SyncSender<Result<(), String>>,
}

struct BridgeProcess {
    child: Child,
    writer_sender: Option<SyncSender<WriterCommand>>,
    writer_thread: Option<JoinHandle<()>>,
    reader: Receiver<Result<BridgeFrame, String>>,
    reader_thread: Option<JoinHandle<()>>,
    reader_overflow: Arc<AtomicBool>,
    stderr_reader: Option<JoinHandle<io::Result<Vec<u8>>>>,
    stderr_cache: Option<String>,
    protocol_version: u16,
    io_timeout: Duration,
    shutdown_timeout: Duration,
}

impl BridgeProcess {
    fn spawn(config: &ValidatedConfig) -> Result<Self, BridgeProcessError> {
        let mut command = Command::new(&config.ruby_executable);
        command
            .arg("--")
            .arg(&config.service_entrypoint)
            .current_dir(&config.project_root)
            .env_clear()
            .envs(&config.environment)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|error| {
            BridgeProcessError::SpawnFailed(format!(
                "cannot execute {}: {error}",
                config.ruby_executable.display()
            ))
        })?;
        let stdin = match child.stdin.take() {
            Some(stdin) => stdin,
            None => {
                let _ = terminate_child(&mut child);
                return Err(BridgeProcessError::SpawnFailed(
                    "bridge stdin was not piped".to_owned(),
                ));
            }
        };
        let stdout = match child.stdout.take() {
            Some(stdout) => stdout,
            None => {
                let _ = terminate_child(&mut child);
                return Err(BridgeProcessError::SpawnFailed(
                    "bridge stdout was not piped".to_owned(),
                ));
            }
        };
        let stderr = match child.stderr.take() {
            Some(stderr) => stderr,
            None => {
                let _ = terminate_child(&mut child);
                return Err(BridgeProcessError::SpawnFailed(
                    "bridge stderr was not piped".to_owned(),
                ));
            }
        };

        let stderr_reader = match spawn_stderr_tail(stderr) {
            Ok(reader) => reader,
            Err(error) => {
                let _ = terminate_child(&mut child);
                return Err(error);
            }
        };
        let (reader_sender, reader) = mpsc::sync_channel(READER_QUEUE_CAPACITY);
        let reader_overflow = Arc::new(AtomicBool::new(false));
        let reader_thread =
            match spawn_frame_reader(stdout, reader_sender, Arc::clone(&reader_overflow)) {
                Ok(reader_thread) => reader_thread,
                Err(error) => {
                    let _ = terminate_child(&mut child);
                    let _ = stderr_reader.join();
                    return Err(error);
                }
            };
        let (writer_sender, writer_receiver) = mpsc::sync_channel(WRITER_QUEUE_CAPACITY);
        let writer_thread = match spawn_frame_writer(stdin, writer_receiver) {
            Ok(writer_thread) => writer_thread,
            Err(error) => {
                let _ = terminate_child(&mut child);
                let _ = reader_thread.join();
                let _ = stderr_reader.join();
                return Err(error);
            }
        };

        Ok(Self {
            child,
            writer_sender: Some(writer_sender),
            writer_thread: Some(writer_thread),
            reader,
            reader_thread: Some(reader_thread),
            reader_overflow,
            stderr_reader: Some(stderr_reader),
            stderr_cache: None,
            protocol_version: ipc::IPC_PROTOCOL_VERSION,
            io_timeout: config.io_timeout,
            shutdown_timeout: config.shutdown_timeout,
        })
    }

    fn initialize(
        &mut self,
        config: &ValidatedConfig,
        actual_runtime: RubyRuntimeVersion,
    ) -> Result<(), BridgeProcessError> {
        let counter = SESSION_COUNTER.fetch_add(1, Ordering::Relaxed);
        let session_id = format!("{}-{counter}", std::process::id());
        self.write_frame(
            BridgeFrame::HostHello(HandshakeRequest {
                session_id,
                supported_protocol_versions: vec![ipc::IPC_PROTOCOL_VERSION],
                host_version: env!("CARGO_PKG_VERSION").to_owned(),
            }),
            config.startup_timeout,
        )?;

        let handshake = self.receive_frame(config.startup_timeout)?;
        let response = match handshake {
            BridgeFrame::ServiceHello(response) => response,
            BridgeFrame::HandshakeRejected(rejection) => {
                return Err(BridgeProcessError::ServiceRejected(rejection.error))
            }
            _ => {
                return Err(BridgeProcessError::Protocol(
                    "expected service handshake response".to_owned(),
                ))
            }
        };
        if response.selected_protocol_version != ipc::IPC_PROTOCOL_VERSION {
            return Err(BridgeProcessError::Protocol(format!(
                "service selected unsupported protocol version {}",
                response.selected_protocol_version
            )));
        }
        let reported_runtime =
            parse_reported_runtime_version(&response.ruby_version).ok_or_else(|| {
                BridgeProcessError::Protocol(format!(
                    "service reported an invalid Ruby version {:?}",
                    response.ruby_version
                ))
            })?;
        if reported_runtime != actual_runtime || reported_runtime != config.required_runtime {
            return Err(BridgeProcessError::RuntimeVersionMismatch {
                expected: config.required_runtime,
                actual: response.ruby_version,
            });
        }

        self.write_frame(
            BridgeFrame::HostMessage(HostEnvelope {
                protocol_version: ipc::IPC_PROTOCOL_VERSION,
                message: HostMessage::Request {
                    request_id: RequestId(1),
                    request: HostRequest::ConfigureSession {
                        policy: config.session_policy.clone(),
                    },
                },
            }),
            config.startup_timeout,
        )?;
        let configured = self.receive_service_message(config.startup_timeout)?;
        match configured {
            ServiceMessage::Response {
                request_id: RequestId(1),
                outcome: ResponseOutcome::Accepted(HostResponse::SessionConfigured),
            } => Ok(()),
            ServiceMessage::Response {
                request_id: RequestId(1),
                outcome: ResponseOutcome::Rejected(error),
            } => Err(BridgeProcessError::ServiceRejected(error)),
            _ => Err(BridgeProcessError::Protocol(
                "expected successful session configuration response".to_owned(),
            )),
        }
    }

    fn write_frame(
        &mut self,
        frame: BridgeFrame,
        timeout: Duration,
    ) -> Result<(), BridgeProcessError> {
        let bytes = encode_frame(&frame)?;
        let (completion_sender, completion_receiver) = mpsc::sync_channel(1);
        let sender = self
            .writer_sender
            .as_ref()
            .ok_or(BridgeProcessError::NotRunning)?;
        sender
            .try_send(WriterCommand {
                bytes,
                completion: completion_sender,
            })
            .map_err(|error| match error {
                TrySendError::Full(_) => BridgeProcessError::InputQueueSaturated,
                TrySendError::Disconnected(_) => {
                    BridgeProcessError::Io("bridge input writer stopped".to_owned())
                }
            })?;
        match completion_receiver.recv_timeout(timeout) {
            Ok(Ok(())) => Ok(()),
            Ok(Err(message)) => Err(BridgeProcessError::Io(message)),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                terminate_child(&mut self.child)?;
                Err(BridgeProcessError::TimedOut("writing an IPC frame"))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                let _ = terminate_child(&mut self.child);
                Err(BridgeProcessError::Io(
                    "bridge input writer stopped without a result".to_owned(),
                ))
            }
        }
    }

    fn receive_frame(&mut self, timeout: Duration) -> Result<BridgeFrame, BridgeProcessError> {
        let deadline = Instant::now() + timeout;
        loop {
            if self.reader_overflow.load(Ordering::Acquire) {
                terminate_child(&mut self.child)?;
                return Err(BridgeProcessError::ReaderQueueSaturated);
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(BridgeProcessError::TimedOut("waiting for an IPC frame"));
            }
            match self.reader.recv_timeout(remaining.min(CHILD_POLL_INTERVAL)) {
                Ok(Ok(frame)) => return Ok(frame),
                Ok(Err(message)) => {
                    let _ = terminate_child(&mut self.child);
                    return Err(BridgeProcessError::Protocol(message));
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if let Some(status) = self.child.try_wait().map_err(|error| {
                        BridgeProcessError::Io(format!("cannot inspect bridge process: {error}"))
                    })? {
                        return Err(self.child_exited(status));
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    let status = self.child.try_wait().map_err(|error| {
                        BridgeProcessError::Io(format!("cannot inspect bridge process: {error}"))
                    })?;
                    return match status {
                        Some(status) => Err(self.child_exited(status)),
                        None => Err(BridgeProcessError::Protocol(
                            "bridge output reader stopped unexpectedly".to_owned(),
                        )),
                    };
                }
            }
        }
    }

    fn receive_service_message(
        &mut self,
        timeout: Duration,
    ) -> Result<ServiceMessage, BridgeProcessError> {
        let frame = self.receive_frame(timeout)?;
        match frame {
            BridgeFrame::ServiceMessage(ServiceEnvelope {
                protocol_version,
                message,
            }) if protocol_version == self.protocol_version => Ok(message),
            BridgeFrame::ServiceMessage(ServiceEnvelope {
                protocol_version, ..
            }) => {
                let _ = terminate_child(&mut self.child);
                Err(BridgeProcessError::Protocol(format!(
                    "service used protocol version {protocol_version}, expected {}",
                    self.protocol_version
                )))
            }
            _ => {
                let _ = terminate_child(&mut self.child);
                Err(BridgeProcessError::Protocol(
                    "expected a service message after handshake".to_owned(),
                ))
            }
        }
    }

    fn send_message(
        &mut self,
        message: HostMessage,
        timeout: Duration,
    ) -> Result<(), BridgeProcessError> {
        self.write_frame(
            BridgeFrame::HostMessage(HostEnvelope {
                protocol_version: self.protocol_version,
                message,
            }),
            timeout,
        )
    }

    fn shutdown(&mut self, request_id: RequestId) -> Result<(), BridgeProcessError> {
        self.send_message(
            HostMessage::Request {
                request_id,
                request: HostRequest::Shutdown,
            },
            self.io_timeout,
        )?;
        match self.receive_service_message(self.shutdown_timeout)? {
            ServiceMessage::Response {
                request_id: response_id,
                outcome: ResponseOutcome::Accepted(HostResponse::ShutdownAccepted),
            } if response_id == request_id => {}
            ServiceMessage::Response {
                request_id: response_id,
                outcome: ResponseOutcome::Rejected(error),
            } if response_id == request_id => {
                return Err(BridgeProcessError::ServiceRejected(error))
            }
            _ => {
                return Err(BridgeProcessError::Protocol(
                    "expected matching shutdown response".to_owned(),
                ))
            }
        }
        drop(self.writer_sender.take());
        let deadline = Instant::now() + self.shutdown_timeout;
        loop {
            if let Some(status) = self.child.try_wait().map_err(|error| {
                BridgeProcessError::Io(format!("cannot inspect bridge process: {error}"))
            })? {
                let stderr = self.take_stderr()?;
                if !status.success() {
                    return Err(BridgeProcessError::ChildExited {
                        status: status.to_string(),
                        stderr,
                    });
                }
                return Ok(());
            }
            if Instant::now() >= deadline {
                terminate_child(&mut self.child)?;
                return Err(BridgeProcessError::TimedOut("graceful bridge shutdown"));
            }
            thread::sleep(CHILD_POLL_INTERVAL);
        }
    }

    fn child_exited(&mut self, status: ExitStatus) -> BridgeProcessError {
        let stderr = self.take_stderr().unwrap_or_else(|error| error.to_string());
        BridgeProcessError::ChildExited {
            status: status.to_string(),
            stderr,
        }
    }

    fn take_stderr(&mut self) -> Result<String, BridgeProcessError> {
        if let Some(stderr) = &self.stderr_cache {
            return Ok(stderr.clone());
        }
        let bytes = match self.stderr_reader.take() {
            Some(reader) => {
                let deadline = Instant::now() + THREAD_DRAIN_TIMEOUT;
                while !reader.is_finished() && Instant::now() < deadline {
                    thread::sleep(CHILD_POLL_INTERVAL);
                }
                if !reader.is_finished() {
                    return Err(BridgeProcessError::Io(
                        "bridge stderr pipe remained open after process exit".to_owned(),
                    ));
                }
                reader.join().map_err(|_| {
                    BridgeProcessError::Io("bridge stderr reader panicked".to_owned())
                })?
            }
            None => Ok(Vec::new()),
        }
        .map_err(|error| BridgeProcessError::Io(error.to_string()))?;
        let stderr = String::from_utf8_lossy(&bytes).into_owned();
        self.stderr_cache = Some(stderr.clone());
        Ok(stderr)
    }
}

impl Drop for BridgeProcess {
    fn drop(&mut self) {
        drop(self.writer_sender.take());
        let _ = terminate_child(&mut self.child);
        if let Some(reader) = self.reader_thread.take() {
            if reader.is_finished() {
                let _ = reader.join();
            }
        }
        if let Some(writer) = self.writer_thread.take() {
            if writer.is_finished() {
                let _ = writer.join();
            }
        }
        if let Some(stderr) = self.stderr_reader.take() {
            if stderr.is_finished() {
                let _ = stderr.join();
            }
        }
    }
}

fn terminate_child(child: &mut Child) -> Result<(), BridgeProcessError> {
    if child
        .try_wait()
        .map_err(|error| BridgeProcessError::Io(format!("cannot inspect child process: {error}")))?
        .is_some()
    {
        return Ok(());
    }
    if let Err(kill_error) = child.kill() {
        if child
            .try_wait()
            .map_err(|error| {
                BridgeProcessError::Io(format!("cannot inspect child process: {error}"))
            })?
            .is_some()
        {
            return Ok(());
        }
        return Err(BridgeProcessError::Io(format!(
            "cannot terminate child process: {kill_error}"
        )));
    }
    child
        .wait()
        .map(|_| ())
        .map_err(|error| BridgeProcessError::Io(format!("cannot wait for child process: {error}")))
}

fn spawn_frame_reader(
    mut stdout: impl Read + Send + 'static,
    sender: SyncSender<Result<BridgeFrame, String>>,
    overflow: Arc<AtomicBool>,
) -> Result<JoinHandle<()>, BridgeProcessError> {
    thread::Builder::new()
        .name("ruby-bridge-stdout".to_owned())
        .spawn(move || loop {
            let next = read_frame(&mut stdout);
            match next {
                Ok(Some(frame)) => match sender.try_send(Ok(frame)) {
                    Ok(()) => {}
                    Err(TrySendError::Full(_)) => {
                        overflow.store(true, Ordering::Release);
                        return;
                    }
                    Err(TrySendError::Disconnected(_)) => return,
                },
                Ok(None) => return,
                Err(error) => {
                    if let Err(TrySendError::Full(_)) = sender.try_send(Err(error.to_string())) {
                        overflow.store(true, Ordering::Release);
                    }
                    return;
                }
            }
        })
        .map_err(|error| BridgeProcessError::SpawnFailed(error.to_string()))
}

fn spawn_frame_writer(
    mut stdin: ChildStdin,
    receiver: Receiver<WriterCommand>,
) -> Result<JoinHandle<()>, BridgeProcessError> {
    thread::Builder::new()
        .name("ruby-bridge-stdin".to_owned())
        .spawn(move || {
            while let Ok(command) = receiver.recv() {
                let result = stdin
                    .write_all(&command.bytes)
                    .and_then(|_| stdin.flush())
                    .map_err(|error| error.to_string());
                let should_stop = result.is_err();
                let _ = command.completion.send(result);
                if should_stop {
                    return;
                }
            }
        })
        .map_err(|error| BridgeProcessError::SpawnFailed(error.to_string()))
}

fn read_frame(reader: &mut impl Read) -> Result<Option<BridgeFrame>, BridgeProcessError> {
    let mut prefix = [0; 4];
    match reader.read(&mut prefix[..1]) {
        Ok(0) => return Ok(None),
        Ok(1) => {}
        Ok(_) => unreachable!("one-byte read buffer cannot return more than one byte"),
        Err(error) => return Err(BridgeProcessError::Io(error.to_string())),
    }
    reader.read_exact(&mut prefix[1..]).map_err(|error| {
        BridgeProcessError::Protocol(format!("truncated frame length: {error}"))
    })?;
    let length = u32::from_be_bytes(prefix) as usize;
    if length == 0 || length > ipc::MAX_FRAME_SIZE_BYTES {
        return Err(BridgeProcessError::Protocol(format!(
            "incoming IPC frame has invalid size {length}"
        )));
    }
    let mut body = vec![0; length];
    reader
        .read_exact(&mut body)
        .map_err(|error| BridgeProcessError::Protocol(format!("truncated frame body: {error}")))?;
    let frame = serde_json::from_slice(&body)
        .map_err(|error| BridgeProcessError::Protocol(format!("invalid JSON frame: {error}")))?;
    Ok(Some(frame))
}

fn encode_frame(frame: &BridgeFrame) -> Result<Vec<u8>, BridgeProcessError> {
    let body = serde_json::to_vec(frame)
        .map_err(|error| BridgeProcessError::Protocol(error.to_string()))?;
    if body.is_empty() || body.len() > ipc::MAX_FRAME_SIZE_BYTES {
        return Err(BridgeProcessError::Protocol(format!(
            "outgoing IPC frame has invalid size {}",
            body.len()
        )));
    }
    let mut bytes = Vec::with_capacity(body.len() + 4);
    bytes.extend_from_slice(&(body.len() as u32).to_be_bytes());
    bytes.extend_from_slice(&body);
    Ok(bytes)
}

fn spawn_stderr_tail(
    reader: impl Read + Send + 'static,
) -> Result<JoinHandle<io::Result<Vec<u8>>>, BridgeProcessError> {
    thread::Builder::new()
        .name("ruby-bridge-stderr".to_owned())
        .spawn(move || {
            let mut reader = reader;
            let mut tail = VecDeque::with_capacity(MAX_STDERR_TAIL_BYTES);
            let mut buffer = [0; 4096];
            loop {
                let count = reader.read(&mut buffer)?;
                if count == 0 {
                    return Ok(tail.into_iter().collect());
                }
                for byte in &buffer[..count] {
                    if tail.len() == MAX_STDERR_TAIL_BYTES {
                        tail.pop_front();
                    }
                    tail.push_back(*byte);
                }
            }
        })
        .map_err(|error| BridgeProcessError::SpawnFailed(error.to_string()))
}

pub struct RubyCompatSupervisor {
    config: Option<BridgeConfig>,
    process: Option<BridgeProcess>,
    next_request_id: u64,
}

impl RubyCompatSupervisor {
    pub fn new(config: Option<BridgeConfig>) -> Self {
        Self {
            config,
            process: None,
            next_request_id: 1,
        }
    }

    pub fn is_running(&self) -> bool {
        self.process.is_some()
    }

    pub fn start(&mut self) -> Result<bool, BridgeProcessError> {
        if self.process.is_some() {
            return Err(BridgeProcessError::AlreadyRunning);
        }
        let Some(config) = &self.config else {
            return Ok(false);
        };
        let validated = config.validate()?;
        let runtime_output = probe_runtime(&validated)?;
        let actual_runtime = parse_runtime_version(&runtime_output).ok_or_else(|| {
            BridgeProcessError::RuntimeProbeFailed(format!(
                "could not parse Ruby version from {:?}",
                runtime_output.trim()
            ))
        })?;
        if actual_runtime != validated.required_runtime {
            return Err(BridgeProcessError::RuntimeVersionMismatch {
                expected: validated.required_runtime,
                actual: runtime_output.trim().to_owned(),
            });
        }

        let mut process = BridgeProcess::spawn(&validated)?;
        process.initialize(&validated, actual_runtime)?;
        self.process = Some(process);
        self.next_request_id = 2;
        Ok(true)
    }

    pub fn restart(&mut self) -> Result<bool, BridgeProcessError> {
        if self.config.is_none() {
            return Ok(false);
        }
        self.shutdown()?;
        self.start()
    }

    pub fn shutdown(&mut self) -> Result<bool, BridgeProcessError> {
        let Some(mut process) = self.process.take() else {
            return Ok(false);
        };
        let request_id = RequestId(self.next_request_id);
        self.next_request_id = self
            .next_request_id
            .checked_add(1)
            .ok_or(BridgeProcessError::RequestIdExhausted)?;
        process.shutdown(request_id)?;
        Ok(true)
    }

    pub fn send_request(&mut self, request: HostRequest) -> Result<RequestId, BridgeProcessError> {
        let process = self
            .process
            .as_mut()
            .ok_or(BridgeProcessError::NotRunning)?;
        let request_id = RequestId(self.next_request_id);
        self.next_request_id = self
            .next_request_id
            .checked_add(1)
            .ok_or(BridgeProcessError::RequestIdExhausted)?;
        process.send_message(
            HostMessage::Request {
                request_id,
                request,
            },
            process.io_timeout,
        )?;
        Ok(request_id)
    }

    pub fn send_callback_response(
        &mut self,
        run_id: String,
        callback_id: CallbackId,
        outcome: CallbackOutcome,
    ) -> Result<(), BridgeProcessError> {
        let process = self
            .process
            .as_mut()
            .ok_or(BridgeProcessError::NotRunning)?;
        process.send_message(
            HostMessage::CallbackResponse {
                run_id,
                callback_id,
                outcome,
            },
            process.io_timeout,
        )
    }

    pub fn receive_message(
        &mut self,
        timeout: Duration,
    ) -> Result<ServiceMessage, BridgeProcessError> {
        self.process
            .as_mut()
            .ok_or(BridgeProcessError::NotRunning)?
            .receive_service_message(timeout)
    }
}

#[cfg(test)]
#[path = "process_tests.rs"]
mod tests;

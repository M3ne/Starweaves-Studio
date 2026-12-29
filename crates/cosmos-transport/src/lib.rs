//! TCP, UDP, serial, streams, and protocol traits.

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::time::Duration;

pub use cosmos_config::{Diagnostic as SourceDiagnostic, DiagnosticSeverity, SourceLocation};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransportErrorKind {
    Disconnected,
    Timeout,
    InvalidConfiguration,
    InvalidFrame,
    Io,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransportError {
    pub kind: TransportErrorKind,
    pub message: String,
    pub location: Option<SourceLocation>,
}

impl TransportError {
    pub fn new(kind: TransportErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            location: None,
        }
    }

    pub fn at(mut self, location: SourceLocation) -> Self {
        self.location = Some(location);
        self
    }

    pub fn diagnostic(&self) -> Option<SourceDiagnostic> {
        self.location.clone().map(|location| SourceDiagnostic {
            severity: DiagnosticSeverity::Error,
            message: self.message.clone(),
            location,
        })
    }
}

pub type TransportResult<T> = Result<T, TransportError>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionState {
    Configured,
    Starting,
    Connected,
    Disconnected,
    Reconnecting,
    Stopping,
    Stopped,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProtocolDirection {
    Read,
    Write,
    ReadWrite,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProtocolConfig {
    pub name: String,
    pub direction: ProtocolDirection,
    pub arguments: Vec<String>,
    pub location: Option<SourceLocation>,
}

impl ProtocolConfig {
    pub fn validate(&self) -> TransportResult<()> {
        if self.name.trim().is_empty() {
            let error = TransportError::new(
                TransportErrorKind::InvalidConfiguration,
                "protocol name cannot be empty",
            );
            return Err(if let Some(location) = &self.location {
                error.at(location.clone())
            } else {
                error
            });
        }
        match self.name.as_str() {
            "FixedProtocol"
            | "LengthProtocol"
            | "TerminatedProtocol"
            | "CrcProtocol"
            | "OverrideProtocol"
            | "IgnorePacketProtocol"
            | "TemplateProtocol"
            | "BurstProtocol"
            | "PreidentifiedProtocol" => Ok(()),
            _ => {
                let error = TransportError::new(
                    TransportErrorKind::InvalidConfiguration,
                    format!("unsupported protocol '{}'", self.name),
                );
                Err(if let Some(location) = &self.location {
                    error.at(location.clone())
                } else {
                    error
                })
            }
        }
    }

    pub fn to_protocol(&self) -> TransportResult<Box<dyn Protocol>> {
        self.validate()?;
        match self.name.as_str() {
            "FixedProtocol" => {
                let frame_size = self.arguments.first().and_then(|value| value.parse().ok());
                let Some(frame_size) = frame_size else {
                    let error = TransportError::new(
                        TransportErrorKind::InvalidConfiguration,
                        "FixedProtocol requires a positive frame size",
                    );
                    return Err(if let Some(location) = &self.location {
                        error.at(location.clone())
                    } else {
                        error
                    });
                };
                Ok(Box::new(FixedLengthProtocol::new(
                    frame_size,
                    self.direction,
                )?))
            }
            "LengthProtocol" => {
                if self.arguments.len() < 3 {
                    let error = TransportError::new(
                        TransportErrorKind::InvalidConfiguration,
                        "LengthProtocol requires offset, width, and shift",
                    );
                    return Err(if let Some(location) = &self.location {
                        error.at(location.clone())
                    } else {
                        error
                    });
                }
                let offset = self.arguments[0].parse::<usize>().ok();
                let width = self.arguments[1].parse::<usize>().ok();
                let shift = self.arguments[2].parse::<i64>().ok();
                let (Some(offset), Some(width), Some(shift)) = (offset, width, shift) else {
                    let error = TransportError::new(
                        TransportErrorKind::InvalidConfiguration,
                        "LengthProtocol offset, width, and shift must be integers",
                    );
                    return Err(if let Some(location) = &self.location {
                        error.at(location.clone())
                    } else {
                        error
                    });
                };
                Ok(Box::new(LengthProtocol::new(
                    offset,
                    width,
                    shift,
                    self.direction,
                )?))
            }
            "TerminatedProtocol" => {
                let Some(delimiter) = self.arguments.first() else {
                    let error = TransportError::new(
                        TransportErrorKind::InvalidConfiguration,
                        "TerminatedProtocol requires a delimiter",
                    );
                    return Err(if let Some(location) = &self.location {
                        error.at(location.clone())
                    } else {
                        error
                    });
                };
                let delimiter = parse_protocol_delimiter(delimiter).ok_or_else(|| {
                    let error = TransportError::new(
                        TransportErrorKind::InvalidConfiguration,
                        "TerminatedProtocol delimiter must be hexadecimal or text",
                    );
                    if let Some(location) = &self.location {
                        error.at(location.clone())
                    } else {
                        error
                    }
                })?;
                Ok(Box::new(TerminatedProtocol::new(
                    delimiter,
                    self.direction,
                )?))
            }
            "CrcProtocol" => Ok(Box::new(CrcProtocol::new(
                CrcVariant::Crc16Ccitt,
                self.direction,
            ))),
            "OverrideProtocol" => Ok(Box::new(OverrideProtocol::new(self.direction))),
            "IgnorePacketProtocol" => {
                let (Some(target), Some(packet)) = (self.arguments.first(), self.arguments.get(1))
                else {
                    let error = TransportError::new(
                        TransportErrorKind::InvalidConfiguration,
                        "IgnorePacketProtocol requires target and packet names",
                    );
                    return Err(if let Some(location) = &self.location {
                        error.at(location.clone())
                    } else {
                        error
                    });
                };
                Ok(Box::new(IgnorePacketProtocol::new(
                    target.clone(),
                    packet.clone(),
                )))
            }
            "TemplateProtocol" | "BurstProtocol" | "PreidentifiedProtocol" => {
                let error = TransportError::new(
                    TransportErrorKind::InvalidConfiguration,
                    format!(
                        "protocol '{}' is not implemented in this runtime subset",
                        self.name
                    ),
                );
                Err(if let Some(location) = &self.location {
                    error.at(location.clone())
                } else {
                    error
                })
            }
            _ => unreachable!("protocol name is validated first"),
        }
    }
}

fn parse_protocol_delimiter(delimiter: &str) -> Option<Vec<u8>> {
    if let Some(hex) = delimiter
        .strip_prefix("0x")
        .or_else(|| delimiter.strip_prefix("0X"))
    {
        if hex.len() % 2 != 0 {
            return None;
        }
        (0..hex.len())
            .step_by(2)
            .map(|index| u8::from_str_radix(&hex[index..index + 2], 16).ok())
            .collect()
    } else if !delimiter.is_empty() {
        Some(delimiter.as_bytes().to_vec())
    } else {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProtocolState {
    Idle,
    Collecting,
    PacketReady,
    Failed,
}

pub trait ByteStream: Read + Write {
    fn set_read_timeout(&mut self, timeout: Option<Duration>) -> TransportResult<()>;
    fn set_write_timeout(&mut self, timeout: Option<Duration>) -> TransportResult<()>;
}

impl ByteStream for TcpStream {
    fn set_read_timeout(&mut self, timeout: Option<Duration>) -> TransportResult<()> {
        TcpStream::set_read_timeout(self, timeout)
            .map_err(|error| TransportError::new(TransportErrorKind::Io, error.to_string()))
    }

    fn set_write_timeout(&mut self, timeout: Option<Duration>) -> TransportResult<()> {
        TcpStream::set_write_timeout(self, timeout)
            .map_err(|error| TransportError::new(TransportErrorKind::Io, error.to_string()))
    }
}

#[derive(Debug)]
pub struct InMemoryStream {
    inbound: VecDeque<u8>,
    outbound: VecDeque<u8>,
    state: ConnectionState,
}

impl InMemoryStream {
    pub fn new() -> Self {
        Self {
            inbound: VecDeque::new(),
            outbound: VecDeque::new(),
            state: ConnectionState::Connected,
        }
    }

    pub fn push_inbound(&mut self, bytes: &[u8]) {
        self.inbound.extend(bytes);
    }

    pub fn take_outbound(&mut self) -> Vec<u8> {
        self.outbound.drain(..).collect()
    }

    pub fn outbound_len(&self) -> usize {
        self.outbound.len()
    }
}

impl Default for InMemoryStream {
    fn default() -> Self {
        Self::new()
    }
}

impl Read for InMemoryStream {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = buffer.len().min(self.inbound.len());
        for (index, byte) in self.inbound.drain(..count).enumerate() {
            buffer[index] = byte;
        }
        Ok(count)
    }
}

impl Write for InMemoryStream {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.outbound.extend(buffer);
        Ok(buffer.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl ByteStream for InMemoryStream {
    fn set_read_timeout(&mut self, _timeout: Option<Duration>) -> TransportResult<()> {
        Ok(())
    }

    fn set_write_timeout(&mut self, _timeout: Option<Duration>) -> TransportResult<()> {
        Ok(())
    }
}

impl Transport for InMemoryStream {
    fn state(&self) -> ConnectionState {
        self.state
    }

    fn start(&mut self) -> TransportResult<()> {
        self.state = ConnectionState::Connected;
        Ok(())
    }

    fn stop(&mut self) -> TransportResult<()> {
        self.state = ConnectionState::Stopped;
        Ok(())
    }

    fn reconnect(&mut self) -> TransportResult<()> {
        self.state = ConnectionState::Reconnecting;
        self.state = ConnectionState::Connected;
        Ok(())
    }

    fn send(&mut self, bytes: &[u8]) -> TransportResult<()> {
        if self.state != ConnectionState::Connected {
            return Err(TransportError::new(
                TransportErrorKind::Disconnected,
                "in-memory transport is disconnected",
            ));
        }
        self.outbound.extend(bytes);
        Ok(())
    }

    fn receive(&mut self, buffer: &mut [u8]) -> TransportResult<usize> {
        if self.state != ConnectionState::Connected {
            return Err(TransportError::new(
                TransportErrorKind::Disconnected,
                "in-memory transport is disconnected",
            ));
        }
        let count = buffer.len().min(self.inbound.len());
        for (index, byte) in self.inbound.drain(..count).enumerate() {
            buffer[index] = byte;
        }
        Ok(count)
    }
}

pub trait SerialTransport: Transport {
    fn set_baud_rate(&mut self, baud_rate: u32) -> TransportResult<()>;
    fn set_data_bits(&mut self, data_bits: u8) -> TransportResult<()>;
    fn set_stop_bits(&mut self, stop_bits: u8) -> TransportResult<()>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InterfaceStatus {
    pub name: String,
    pub state: ConnectionState,
    pub reconnect_attempt: u32,
    pub last_error: Option<TransportError>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InterfaceErrorPolicy {
    Stop,
    Retry,
    Disconnect,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InterfaceConfig {
    pub name: String,
    pub reconnect_delay: Duration,
    pub read_timeout: Duration,
    pub write_timeout: Duration,
    pub reconnect_attempt_limit: u32,
    pub receive_queue_capacity: usize,
    pub send_queue_capacity: usize,
    pub error_policy: InterfaceErrorPolicy,
    pub location: Option<SourceLocation>,
}

impl InterfaceConfig {
    pub fn validate(&self) -> TransportResult<()> {
        if self.name.trim().is_empty() {
            let error = TransportError::new(
                TransportErrorKind::InvalidConfiguration,
                "interface name cannot be empty",
            );
            return Err(if let Some(location) = &self.location {
                error.at(location.clone())
            } else {
                error
            });
        }
        if self.receive_queue_capacity == 0 || self.send_queue_capacity == 0 {
            return Err(TransportError::new(
                TransportErrorKind::InvalidConfiguration,
                "interface queue capacities must be greater than zero",
            ));
        }
        Ok(())
    }
}

pub trait Transport {
    fn state(&self) -> ConnectionState;
    fn start(&mut self) -> TransportResult<()>;
    fn stop(&mut self) -> TransportResult<()>;
    fn reconnect(&mut self) -> TransportResult<()>;
    fn send(&mut self, bytes: &[u8]) -> TransportResult<()>;
    fn receive(&mut self, buffer: &mut [u8]) -> TransportResult<usize>;
}

pub trait Stream: Read + Write {
    fn set_read_timeout(&mut self, timeout: Option<Duration>) -> TransportResult<()>;
    fn set_write_timeout(&mut self, timeout: Option<Duration>) -> TransportResult<()>;
}

impl<T: ByteStream> Stream for T {
    fn set_read_timeout(&mut self, timeout: Option<Duration>) -> TransportResult<()> {
        ByteStream::set_read_timeout(self, timeout)
    }

    fn set_write_timeout(&mut self, timeout: Option<Duration>) -> TransportResult<()> {
        ByteStream::set_write_timeout(self, timeout)
    }
}

pub trait Interface: Transport {
    fn name(&self) -> &str;
    fn lifecycle_status(&self) -> InterfaceStatus;
}

pub trait Router {
    fn add_route(&mut self, target: String);
    fn remove_route(&mut self, target: &str);
    fn routes(&self) -> &[String];
    fn route_packet(&self, target: &str, bytes: &[u8]) -> TransportResult<Vec<u8>>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InterfaceCommand {
    Start,
    Stop,
    Reconnect,
    Cancel,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InterfaceEvent {
    StateChanged(ConnectionState),
    Received(Vec<u8>),
    Sent(Vec<u8>),
    Error(TransportError),
}

#[derive(Debug)]
pub struct InterfaceLifecycle {
    status: InterfaceStatus,
    config: InterfaceConfig,
    receive_queue: BoundedQueue<Vec<u8>>,
    send_queue: BoundedQueue<Vec<u8>>,
    cancelled: bool,
}

impl InterfaceLifecycle {
    pub fn new(config: InterfaceConfig) -> TransportResult<Self> {
        config.validate()?;
        let receive_queue = BoundedQueue::new(config.receive_queue_capacity)?;
        let send_queue = BoundedQueue::new(config.send_queue_capacity)?;
        let status = InterfaceStatus {
            name: config.name.clone(),
            state: ConnectionState::Configured,
            reconnect_attempt: 0,
            last_error: None,
        };
        Ok(Self {
            status,
            config,
            receive_queue,
            send_queue,
            cancelled: false,
        })
    }

    pub fn status(&self) -> &InterfaceStatus {
        &self.status
    }

    pub fn receive_queue_len(&self) -> usize {
        self.receive_queue.len()
    }

    pub fn send_queue_len(&self) -> usize {
        self.send_queue.len()
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled
    }

    pub fn enqueue_send(&mut self, bytes: &[u8]) -> TransportResult<()> {
        if self.cancelled {
            return Err(TransportError::new(
                TransportErrorKind::Disconnected,
                "interface lifecycle is cancelled",
            ));
        }
        self.send_queue.push(bytes.to_vec())
    }

    pub fn dequeue_receive(&mut self) -> Option<Vec<u8>> {
        self.receive_queue.pop()
    }

    pub fn handle_command(
        &mut self,
        command: InterfaceCommand,
        transport: &mut dyn Transport,
    ) -> TransportResult<Vec<InterfaceEvent>> {
        let mut events = Vec::new();
        match command {
            InterfaceCommand::Start => {
                self.cancelled = false;
                self.status.state = ConnectionState::Starting;
                events.push(InterfaceEvent::StateChanged(ConnectionState::Starting));
                transport.start().inspect_err(|error| {
                    self.status.state = ConnectionState::Failed;
                    self.status.last_error = Some(error.clone());
                    events.push(InterfaceEvent::Error(error.clone()));
                })?;
                self.status.state = transport.state();
                events.push(InterfaceEvent::StateChanged(self.status.state));
            }
            InterfaceCommand::Stop => {
                self.cancelled = true;
                self.status.state = ConnectionState::Stopping;
                events.push(InterfaceEvent::StateChanged(ConnectionState::Stopping));
                transport.stop().inspect_err(|error| {
                    self.status.state = ConnectionState::Failed;
                    self.status.last_error = Some(error.clone());
                    events.push(InterfaceEvent::Error(error.clone()));
                })?;
                self.receive_queue.clear();
                self.send_queue.clear();
                self.status.state = ConnectionState::Stopped;
                events.push(InterfaceEvent::StateChanged(ConnectionState::Stopped));
            }
            InterfaceCommand::Reconnect => {
                if self.cancelled {
                    return Err(TransportError::new(
                        TransportErrorKind::Disconnected,
                        "cannot reconnect a cancelled interface",
                    ));
                }
                self.status.state = ConnectionState::Reconnecting;
                events.push(InterfaceEvent::StateChanged(ConnectionState::Reconnecting));
                transport.reconnect().inspect_err(|error| {
                    self.status.reconnect_attempt = self.status.reconnect_attempt.saturating_add(1);
                    self.status.state = ConnectionState::Failed;
                    self.status.last_error = Some(error.clone());
                    events.push(InterfaceEvent::Error(error.clone()));
                })?;
                self.status.reconnect_attempt = self.status.reconnect_attempt.saturating_add(1);
                if self.status.reconnect_attempt > self.config.reconnect_attempt_limit {
                    let error = TransportError::new(
                        TransportErrorKind::Disconnected,
                        "interface reconnect attempt limit exceeded",
                    );
                    self.status.state = ConnectionState::Failed;
                    self.status.last_error = Some(error.clone());
                    events.push(InterfaceEvent::Error(error.clone()));
                    return Err(error);
                }
                self.status.state = transport.state();
                events.push(InterfaceEvent::StateChanged(self.status.state));
            }
            InterfaceCommand::Cancel => {
                self.cancelled = true;
                self.receive_queue.clear();
                self.send_queue.clear();
                let _ = transport.stop();
                self.status.state = ConnectionState::Stopped;
                events.push(InterfaceEvent::StateChanged(ConnectionState::Stopped));
            }
        }
        Ok(events)
    }

    pub fn poll_send(
        &mut self,
        transport: &mut dyn Transport,
    ) -> TransportResult<Vec<InterfaceEvent>> {
        if self.cancelled {
            return Ok(Vec::new());
        }
        let mut events = Vec::new();
        while let Some(bytes) = self.send_queue.pop() {
            if let Err(error) = transport.send(&bytes) {
                self.handle_transport_error(&error);
                events.push(InterfaceEvent::Error(error));
                break;
            }
            events.push(InterfaceEvent::Sent(bytes));
        }
        Ok(events)
    }

    pub fn poll_receive(
        &mut self,
        transport: &mut dyn Transport,
        buffer_size: usize,
    ) -> TransportResult<Vec<InterfaceEvent>> {
        if self.cancelled {
            return Ok(Vec::new());
        }
        if buffer_size == 0 {
            return Err(TransportError::new(
                TransportErrorKind::InvalidConfiguration,
                "receive buffer size must be greater than zero",
            ));
        }
        let mut buffer = vec![0u8; buffer_size];
        match transport.receive(&mut buffer) {
            Ok(count) => {
                buffer.truncate(count);
                if count == 0 {
                    return Ok(Vec::new());
                }
                if let Err(error) = self.receive_queue.push(buffer.clone()) {
                    self.status.last_error = Some(error.clone());
                    return Ok(vec![InterfaceEvent::Error(error)]);
                }
                Ok(vec![InterfaceEvent::Received(buffer)])
            }
            Err(error) => {
                if error.kind == TransportErrorKind::Timeout {
                    return Ok(Vec::new());
                }
                self.handle_transport_error(&error);
                Ok(vec![InterfaceEvent::Error(error)])
            }
        }
    }

    fn handle_transport_error(&mut self, error: &TransportError) {
        self.status.last_error = Some(error.clone());
        match self.config.error_policy {
            InterfaceErrorPolicy::Stop => {
                self.cancelled = true;
                self.status.state = ConnectionState::Stopped;
            }
            InterfaceErrorPolicy::Disconnect => {
                self.status.state = ConnectionState::Disconnected;
            }
            InterfaceErrorPolicy::Retry => {
                self.status.state = ConnectionState::Reconnecting;
            }
        }
    }

    pub fn graceful_shutdown(&mut self, transport: &mut dyn Transport) -> TransportResult<()> {
        self.cancelled = true;
        self.status.state = ConnectionState::Stopping;
        transport.stop().inspect_err(|error| {
            self.status.state = ConnectionState::Failed;
            self.status.last_error = Some(error.clone());
        })?;
        self.receive_queue.clear();
        self.send_queue.clear();
        self.status.state = ConnectionState::Stopped;
        Ok(())
    }
}

#[derive(Debug)]
pub struct BoundedQueue<T> {
    entries: VecDeque<T>,
    capacity: usize,
}

impl<T> BoundedQueue<T> {
    pub fn new(capacity: usize) -> TransportResult<Self> {
        if capacity == 0 {
            return Err(TransportError::new(
                TransportErrorKind::InvalidConfiguration,
                "queue capacity must be greater than zero",
            ));
        }
        Ok(Self {
            entries: VecDeque::with_capacity(capacity),
            capacity,
        })
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn is_full(&self) -> bool {
        self.entries.len() >= self.capacity
    }

    pub fn push(&mut self, value: T) -> TransportResult<()> {
        if self.is_full() {
            return Err(TransportError::new(
                TransportErrorKind::InvalidConfiguration,
                "bounded queue is full",
            ));
        }
        self.entries.push_back(value);
        Ok(())
    }

    pub fn pop(&mut self) -> Option<T> {
        self.entries.pop_front()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

pub struct TcpClientTransport {
    address: String,
    stream: Option<TcpStream>,
    state: ConnectionState,
}

impl TcpClientTransport {
    pub fn connect(address: impl Into<String>) -> TransportResult<Self> {
        let address = address.into();
        let stream = TcpStream::connect(address.as_str()).map_err(|error| {
            TransportError::new(TransportErrorKind::Disconnected, error.to_string())
        })?;
        Ok(Self {
            address,
            stream: Some(stream),
            state: ConnectionState::Connected,
        })
    }
}

impl Transport for TcpClientTransport {
    fn state(&self) -> ConnectionState {
        self.state
    }

    fn start(&mut self) -> TransportResult<()> {
        if self.state == ConnectionState::Connected {
            return Ok(());
        }
        self.reconnect()
    }

    fn stop(&mut self) -> TransportResult<()> {
        self.stream = None;
        self.state = ConnectionState::Stopped;
        Ok(())
    }

    fn reconnect(&mut self) -> TransportResult<()> {
        self.state = ConnectionState::Reconnecting;
        let stream = TcpStream::connect(self.address.as_str()).map_err(|error| {
            self.state = ConnectionState::Failed;
            TransportError::new(TransportErrorKind::Disconnected, error.to_string())
        })?;
        self.stream = Some(stream);
        self.state = ConnectionState::Connected;
        Ok(())
    }

    fn send(&mut self, bytes: &[u8]) -> TransportResult<()> {
        let stream = self.stream.as_mut().ok_or_else(|| {
            TransportError::new(
                TransportErrorKind::Disconnected,
                "TCP stream is disconnected",
            )
        })?;
        stream
            .write_all(bytes)
            .map_err(|error| TransportError::new(TransportErrorKind::Io, error.to_string()))
    }

    fn receive(&mut self, buffer: &mut [u8]) -> TransportResult<usize> {
        let stream = self.stream.as_mut().ok_or_else(|| {
            TransportError::new(
                TransportErrorKind::Disconnected,
                "TCP stream is disconnected",
            )
        })?;
        stream.read(buffer).map_err(|error| {
            if error.kind() == io::ErrorKind::WouldBlock || error.kind() == io::ErrorKind::TimedOut
            {
                TransportError::new(TransportErrorKind::Timeout, error.to_string())
            } else {
                TransportError::new(TransportErrorKind::Io, error.to_string())
            }
        })
    }
}

pub struct TcpServerTransport {
    listener: Option<TcpListener>,
    stream: Option<TcpStream>,
    state: ConnectionState,
}

impl TcpServerTransport {
    pub fn bind(address: impl ToSocketAddrs) -> TransportResult<Self> {
        let listener = TcpListener::bind(address)
            .map_err(|error| TransportError::new(TransportErrorKind::Io, error.to_string()))?;
        Ok(Self {
            listener: Some(listener),
            stream: None,
            state: ConnectionState::Configured,
        })
    }

    pub fn accept(&mut self) -> TransportResult<()> {
        let listener = self.listener.as_ref().ok_or_else(|| {
            TransportError::new(TransportErrorKind::Disconnected, "TCP listener is stopped")
        })?;
        let (stream, _) = listener
            .accept()
            .map_err(|error| TransportError::new(TransportErrorKind::Io, error.to_string()))?;
        self.stream = Some(stream);
        self.state = ConnectionState::Connected;
        Ok(())
    }
}

impl Transport for TcpServerTransport {
    fn state(&self) -> ConnectionState {
        self.state
    }

    fn start(&mut self) -> TransportResult<()> {
        if self.listener.is_some() {
            self.state = ConnectionState::Starting;
            Ok(())
        } else {
            Err(TransportError::new(
                TransportErrorKind::Disconnected,
                "TCP server listener is stopped",
            ))
        }
    }

    fn stop(&mut self) -> TransportResult<()> {
        self.stream = None;
        self.listener = None;
        self.state = ConnectionState::Stopped;
        Ok(())
    }

    fn reconnect(&mut self) -> TransportResult<()> {
        self.stream = None;
        self.state = ConnectionState::Disconnected;
        Ok(())
    }

    fn send(&mut self, bytes: &[u8]) -> TransportResult<()> {
        let stream = self.stream.as_mut().ok_or_else(|| {
            TransportError::new(
                TransportErrorKind::Disconnected,
                "TCP stream is disconnected",
            )
        })?;
        stream
            .write_all(bytes)
            .map_err(|error| TransportError::new(TransportErrorKind::Io, error.to_string()))
    }

    fn receive(&mut self, buffer: &mut [u8]) -> TransportResult<usize> {
        let stream = self.stream.as_mut().ok_or_else(|| {
            TransportError::new(
                TransportErrorKind::Disconnected,
                "TCP stream is disconnected",
            )
        })?;
        stream
            .read(buffer)
            .map_err(|error| TransportError::new(TransportErrorKind::Io, error.to_string()))
    }
}

pub struct UdpTransport {
    socket: UdpSocket,
    remote: Option<std::net::SocketAddr>,
    state: ConnectionState,
}

impl UdpTransport {
    pub fn bind(address: impl ToSocketAddrs) -> TransportResult<Self> {
        let socket = UdpSocket::bind(address)
            .map_err(|error| TransportError::new(TransportErrorKind::Io, error.to_string()))?;
        Ok(Self {
            socket,
            remote: None,
            state: ConnectionState::Configured,
        })
    }

    pub fn connect(address: impl ToSocketAddrs) -> TransportResult<Self> {
        let socket = UdpSocket::bind("0.0.0.0:0")
            .map_err(|error| TransportError::new(TransportErrorKind::Io, error.to_string()))?;
        let remote = address
            .to_socket_addrs()
            .map_err(|error| TransportError::new(TransportErrorKind::Io, error.to_string()))?
            .next()
            .ok_or_else(|| {
                TransportError::new(
                    TransportErrorKind::InvalidConfiguration,
                    "UDP address resolved to no sockets",
                )
            })?;
        socket.connect(remote).map_err(|error| {
            TransportError::new(TransportErrorKind::Disconnected, error.to_string())
        })?;
        Ok(Self {
            socket,
            remote: Some(remote),
            state: ConnectionState::Connected,
        })
    }

    pub fn set_timeout(&mut self, timeout: Option<Duration>) -> TransportResult<()> {
        self.socket
            .set_read_timeout(timeout)
            .map_err(|error| TransportError::new(TransportErrorKind::Io, error.to_string()))
    }
}

impl Transport for UdpTransport {
    fn state(&self) -> ConnectionState {
        self.state
    }

    fn start(&mut self) -> TransportResult<()> {
        self.state = if self.remote.is_some() {
            ConnectionState::Connected
        } else {
            ConnectionState::Starting
        };
        Ok(())
    }

    fn stop(&mut self) -> TransportResult<()> {
        self.state = ConnectionState::Stopped;
        Ok(())
    }

    fn reconnect(&mut self) -> TransportResult<()> {
        if let Some(remote) = self.remote {
            self.socket.connect(remote).map_err(|error| {
                TransportError::new(TransportErrorKind::Disconnected, error.to_string())
            })?;
            self.state = ConnectionState::Connected;
        } else {
            self.state = ConnectionState::Disconnected;
        }
        Ok(())
    }

    fn send(&mut self, bytes: &[u8]) -> TransportResult<()> {
        self.socket
            .send(bytes)
            .map(|_| ())
            .map_err(|error| TransportError::new(TransportErrorKind::Io, error.to_string()))
    }

    fn receive(&mut self, buffer: &mut [u8]) -> TransportResult<usize> {
        self.socket.recv(buffer).map_err(|error| {
            if error.kind() == io::ErrorKind::WouldBlock || error.kind() == io::ErrorKind::TimedOut
            {
                TransportError::new(TransportErrorKind::Timeout, error.to_string())
            } else {
                TransportError::new(TransportErrorKind::Io, error.to_string())
            }
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProtocolStatus {
    pub name: String,
    pub direction: ProtocolDirection,
    pub state: ProtocolState,
}

pub trait Protocol {
    fn status(&self) -> ProtocolStatus;
    fn read(&mut self, bytes: &[u8]) -> TransportResult<Vec<Vec<u8>>>;
    fn write(&mut self, bytes: &[u8]) -> TransportResult<Vec<u8>>;
}

#[derive(Clone, Debug)]
pub struct FixedLengthProtocol {
    frame_size: usize,
    residue: Vec<u8>,
    status: ProtocolStatus,
}

impl FixedLengthProtocol {
    pub fn new(frame_size: usize, direction: ProtocolDirection) -> TransportResult<Self> {
        if frame_size == 0 {
            return Err(TransportError::new(
                TransportErrorKind::InvalidConfiguration,
                "fixed protocol frame size must be greater than zero",
            ));
        }
        Ok(Self {
            frame_size,
            residue: Vec::new(),
            status: ProtocolStatus {
                name: "FixedProtocol".to_string(),
                direction,
                state: ProtocolState::Idle,
            },
        })
    }
}

impl Protocol for FixedLengthProtocol {
    fn status(&self) -> ProtocolStatus {
        self.status.clone()
    }

    fn read(&mut self, bytes: &[u8]) -> TransportResult<Vec<Vec<u8>>> {
        self.residue.extend_from_slice(bytes);
        let mut packets = Vec::new();
        while self.residue.len() >= self.frame_size {
            packets.push(self.residue.drain(..self.frame_size).collect());
        }
        self.status.state = if packets.is_empty() {
            ProtocolState::Collecting
        } else {
            ProtocolState::PacketReady
        };
        Ok(packets)
    }

    fn write(&mut self, bytes: &[u8]) -> TransportResult<Vec<u8>> {
        if bytes.len() > self.frame_size {
            return Err(TransportError::new(
                TransportErrorKind::InvalidFrame,
                "packet exceeds fixed protocol frame size",
            ));
        }
        let mut output = bytes.to_vec();
        output.resize(self.frame_size, 0);
        self.status.state = ProtocolState::PacketReady;
        Ok(output)
    }
}

#[derive(Clone, Debug)]
pub struct LengthProtocol {
    length_offset_bits: usize,
    length_width_bits: usize,
    length_shift: i64,
    residue: Vec<u8>,
    status: ProtocolStatus,
}

impl LengthProtocol {
    pub fn new(
        length_offset_bits: usize,
        length_width_bits: usize,
        length_shift: i64,
        direction: ProtocolDirection,
    ) -> TransportResult<Self> {
        if length_offset_bits % 8 != 0
            || length_width_bits == 0
            || length_width_bits % 8 != 0
            || length_width_bits > 64
        {
            return Err(TransportError::new(
                TransportErrorKind::InvalidConfiguration,
                "length protocol requires byte-aligned offset and 8-64-bit width",
            ));
        }
        Ok(Self {
            length_offset_bits,
            length_width_bits,
            length_shift,
            residue: Vec::new(),
            status: ProtocolStatus {
                name: "LengthProtocol".to_string(),
                direction,
                state: ProtocolState::Idle,
            },
        })
    }

    fn packet_size(&self) -> TransportResult<Option<usize>> {
        let offset_bytes = self.length_offset_bits / 8;
        let width_bytes = self.length_width_bits / 8;
        let needed = offset_bytes.checked_add(width_bytes).ok_or_else(|| {
            TransportError::new(
                TransportErrorKind::InvalidConfiguration,
                "length protocol range overflow",
            )
        })?;
        if self.residue.len() < needed {
            return Ok(None);
        }
        let mut value = 0u128;
        for byte in &self.residue[offset_bytes..offset_bytes + width_bytes] {
            value = (value << 8) | u128::from(*byte);
        }
        let value = i128::try_from(value).map_err(|_| {
            TransportError::new(
                TransportErrorKind::InvalidFrame,
                "length field exceeds supported i128 range",
            )
        })?;
        let size = value
            .checked_add(i128::from(self.length_shift))
            .ok_or_else(|| {
                TransportError::new(
                    TransportErrorKind::InvalidFrame,
                    "length protocol shift overflow",
                )
            })?;
        if size < 0 {
            return Err(TransportError::new(
                TransportErrorKind::InvalidFrame,
                "length protocol computed a negative packet size",
            ));
        }
        let size = usize::try_from(size).map_err(|_| {
            TransportError::new(
                TransportErrorKind::InvalidFrame,
                "length protocol packet size exceeds usize",
            )
        })?;
        Ok(Some(size))
    }
}

impl Protocol for LengthProtocol {
    fn status(&self) -> ProtocolStatus {
        self.status.clone()
    }

    fn read(&mut self, bytes: &[u8]) -> TransportResult<Vec<Vec<u8>>> {
        self.residue.extend_from_slice(bytes);
        let mut packets = Vec::new();
        loop {
            let Some(size) = self.packet_size()? else {
                self.status.state = ProtocolState::Collecting;
                break;
            };
            if size == 0 {
                return Err(TransportError::new(
                    TransportErrorKind::InvalidFrame,
                    "length protocol produced a zero-size packet",
                ));
            }
            if self.residue.len() < size {
                self.status.state = ProtocolState::Collecting;
                break;
            }
            packets.push(self.residue.drain(..size).collect());
        }
        if !packets.is_empty() {
            self.status.state = ProtocolState::PacketReady;
        }
        Ok(packets)
    }

    fn write(&mut self, bytes: &[u8]) -> TransportResult<Vec<u8>> {
        let offset_bytes = self.length_offset_bits / 8;
        let width_bytes = self.length_width_bits / 8;
        if bytes.len() < offset_bytes + width_bytes {
            return Err(TransportError::new(
                TransportErrorKind::InvalidFrame,
                "packet is shorter than length field",
            ));
        }
        let size = i128::try_from(bytes.len())
            .ok()
            .and_then(|size| size.checked_sub(i128::from(self.length_shift)));
        let Some(size) = size else {
            return Err(TransportError::new(
                TransportErrorKind::InvalidFrame,
                "length field conversion overflow",
            ));
        };
        let max = (1u128 << (width_bytes * 8)) - 1;
        if size < 0 || u128::try_from(size).ok().is_some_and(|value| value > max) {
            return Err(TransportError::new(
                TransportErrorKind::InvalidFrame,
                "packet length does not fit length field",
            ));
        }
        let mut output = bytes.to_vec();
        let value = u128::try_from(size).expect("size checked");
        for index in 0..width_bytes {
            let shift = (width_bytes - index - 1) * 8;
            output[offset_bytes + index] = ((value >> shift) & 0xff) as u8;
        }
        self.status.state = ProtocolState::PacketReady;
        Ok(output)
    }
}

#[derive(Clone, Debug)]
pub struct TerminatedProtocol {
    delimiter: Vec<u8>,
    residue: Vec<u8>,
    status: ProtocolStatus,
}

impl TerminatedProtocol {
    pub fn new(delimiter: impl AsRef<[u8]>, direction: ProtocolDirection) -> TransportResult<Self> {
        let delimiter = delimiter.as_ref().to_vec();
        if delimiter.is_empty() {
            return Err(TransportError::new(
                TransportErrorKind::InvalidConfiguration,
                "terminated protocol delimiter cannot be empty",
            ));
        }
        Ok(Self {
            delimiter,
            residue: Vec::new(),
            status: ProtocolStatus {
                name: "TerminatedProtocol".to_string(),
                direction,
                state: ProtocolState::Idle,
            },
        })
    }
}

impl Protocol for TerminatedProtocol {
    fn status(&self) -> ProtocolStatus {
        self.status.clone()
    }

    fn read(&mut self, bytes: &[u8]) -> TransportResult<Vec<Vec<u8>>> {
        self.residue.extend_from_slice(bytes);
        let mut packets = Vec::new();
        loop {
            let Some(index) = self
                .residue
                .windows(self.delimiter.len())
                .position(|window| window == self.delimiter.as_slice())
            else {
                break;
            };
            let end = index + self.delimiter.len();
            packets.push(self.residue.drain(..end).collect());
        }
        self.status.state = if packets.is_empty() {
            ProtocolState::Collecting
        } else {
            ProtocolState::PacketReady
        };
        Ok(packets)
    }

    fn write(&mut self, bytes: &[u8]) -> TransportResult<Vec<u8>> {
        let mut output = bytes.to_vec();
        output.extend_from_slice(&self.delimiter);
        self.status.state = ProtocolState::PacketReady;
        Ok(output)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrcVariant {
    Crc16Ccitt,
}

#[derive(Clone, Debug)]
pub struct CrcProtocol {
    variant: CrcVariant,
    status: ProtocolStatus,
}

impl CrcProtocol {
    pub fn new(variant: CrcVariant, direction: ProtocolDirection) -> Self {
        Self {
            variant,
            status: ProtocolStatus {
                name: "CrcProtocol".to_string(),
                direction,
                state: ProtocolState::Idle,
            },
        }
    }

    fn crc16_ccitt(bytes: &[u8]) -> u16 {
        let mut crc = 0xffffu16;
        for byte in bytes {
            crc ^= u16::from(*byte) << 8;
            for _ in 0..8 {
                if crc & 0x8000 != 0 {
                    crc = (crc << 1) ^ 0x1021;
                } else {
                    crc <<= 1;
                }
            }
        }
        crc
    }
}

impl Protocol for CrcProtocol {
    fn status(&self) -> ProtocolStatus {
        self.status.clone()
    }

    fn read(&mut self, bytes: &[u8]) -> TransportResult<Vec<Vec<u8>>> {
        if bytes.len() < 2 {
            self.status.state = ProtocolState::Collecting;
            return Ok(Vec::new());
        }
        let payload = &bytes[..bytes.len() - 2];
        let expected = match self.variant {
            CrcVariant::Crc16Ccitt => {
                u16::from_be_bytes([bytes[bytes.len() - 2], bytes[bytes.len() - 1]])
            }
        };
        let actual = match self.variant {
            CrcVariant::Crc16Ccitt => Self::crc16_ccitt(payload),
        };
        if actual != expected {
            self.status.state = ProtocolState::Failed;
            return Err(TransportError::new(
                TransportErrorKind::InvalidFrame,
                "CRC verification failed",
            ));
        }
        self.status.state = ProtocolState::PacketReady;
        Ok(vec![payload.to_vec()])
    }

    fn write(&mut self, bytes: &[u8]) -> TransportResult<Vec<u8>> {
        let crc = match self.variant {
            CrcVariant::Crc16Ccitt => Self::crc16_ccitt(bytes),
        };
        let mut output = bytes.to_vec();
        output.extend_from_slice(&crc.to_be_bytes());
        self.status.state = ProtocolState::PacketReady;
        Ok(output)
    }
}

#[derive(Clone, Debug)]
pub struct OverrideProtocol {
    overrides: Vec<(usize, u8, u8)>,
    status: ProtocolStatus,
}

impl OverrideProtocol {
    pub fn new(direction: ProtocolDirection) -> Self {
        Self {
            overrides: Vec::new(),
            status: ProtocolStatus {
                name: "OverrideProtocol".to_string(),
                direction,
                state: ProtocolState::Idle,
            },
        }
    }

    pub fn add_byte_override(&mut self, offset: usize, mask: u8, value: u8) {
        self.overrides.push((offset, mask, value));
    }
}

impl Protocol for OverrideProtocol {
    fn status(&self) -> ProtocolStatus {
        self.status.clone()
    }

    fn read(&mut self, bytes: &[u8]) -> TransportResult<Vec<Vec<u8>>> {
        let mut packet = bytes.to_vec();
        for (offset, mask, value) in &self.overrides {
            let Some(byte) = packet.get_mut(*offset) else {
                return Err(TransportError::new(
                    TransportErrorKind::InvalidFrame,
                    "override protocol offset exceeds packet",
                ));
            };
            *byte = (*byte & !*mask) | (*value & *mask);
        }
        self.status.state = ProtocolState::PacketReady;
        Ok(vec![packet])
    }

    fn write(&mut self, bytes: &[u8]) -> TransportResult<Vec<u8>> {
        let mut packet = bytes.to_vec();
        for (offset, mask, value) in &self.overrides {
            let Some(byte) = packet.get_mut(*offset) else {
                return Err(TransportError::new(
                    TransportErrorKind::InvalidFrame,
                    "override protocol offset exceeds packet",
                ));
            };
            *byte = (*byte & !*mask) | (*value & *mask);
        }
        self.status.state = ProtocolState::PacketReady;
        Ok(packet)
    }
}

#[derive(Clone, Debug)]
pub struct IgnorePacketProtocol {
    target_packet_names: Vec<(String, String)>,
    status: ProtocolStatus,
}

impl IgnorePacketProtocol {
    pub fn new(target: impl Into<String>, packet: impl Into<String>) -> Self {
        Self {
            target_packet_names: vec![(target.into(), packet.into())],
            status: ProtocolStatus {
                name: "IgnorePacketProtocol".to_string(),
                direction: ProtocolDirection::Read,
                state: ProtocolState::Idle,
            },
        }
    }

    pub fn add(&mut self, target: impl Into<String>, packet: impl Into<String>) {
        self.target_packet_names
            .push((target.into(), packet.into()));
    }

    pub fn matches(&self, target: &str, packet: &str) -> bool {
        self.target_packet_names
            .iter()
            .any(|(ignored_target, ignored_packet)| {
                ignored_target.eq_ignore_ascii_case(target)
                    && ignored_packet.eq_ignore_ascii_case(packet)
            })
    }
}

impl Protocol for IgnorePacketProtocol {
    fn status(&self) -> ProtocolStatus {
        self.status.clone()
    }

    fn read(&mut self, bytes: &[u8]) -> TransportResult<Vec<Vec<u8>>> {
        if bytes.is_empty() {
            self.status.state = ProtocolState::Collecting;
            return Ok(Vec::new());
        }
        self.status.state = ProtocolState::PacketReady;
        Ok(vec![bytes.to_vec()])
    }

    fn write(&mut self, bytes: &[u8]) -> TransportResult<Vec<u8>> {
        self.status.state = ProtocolState::PacketReady;
        Ok(bytes.to_vec())
    }
}

#[derive(Default)]
pub struct ProtocolChain {
    protocols: Vec<Box<dyn Protocol>>,
}

impl ProtocolChain {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, protocol: Box<dyn Protocol>) {
        self.protocols.push(protocol);
    }

    pub fn statuses(&self) -> Vec<ProtocolStatus> {
        self.protocols
            .iter()
            .map(|protocol| protocol.status())
            .collect()
    }

    pub fn read(&mut self, bytes: &[u8]) -> TransportResult<Vec<Vec<u8>>> {
        let mut candidates = vec![bytes.to_vec()];
        for protocol in &mut self.protocols {
            let mut next = Vec::new();
            for candidate in candidates {
                next.extend(protocol.read(&candidate)?);
            }
            candidates = next;
        }
        Ok(candidates)
    }

    pub fn write(&mut self, bytes: &[u8]) -> TransportResult<Vec<u8>> {
        let mut output = bytes.to_vec();
        for protocol in &mut self.protocols {
            output = protocol.write(&output)?;
        }
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn interface_config() -> InterfaceConfig {
        InterfaceConfig {
            name: "TEST_INT".to_string(),
            reconnect_delay: Duration::from_millis(10),
            read_timeout: Duration::from_millis(10),
            write_timeout: Duration::from_millis(10),
            reconnect_attempt_limit: 3,
            receive_queue_capacity: 4,
            send_queue_capacity: 4,
            error_policy: InterfaceErrorPolicy::Retry,
            location: None,
        }
    }

    #[test]
    fn in_memory_stream_round_trip_and_lifecycle() {
        let mut stream = InMemoryStream::new();
        stream.push_inbound(b"abc");
        let mut buffer = [0u8; 3];
        assert_eq!(stream.receive(&mut buffer).unwrap(), 3);
        assert_eq!(&buffer, b"abc");
        stream.send(b"def").unwrap();
        assert_eq!(stream.take_outbound(), b"def");
        stream.stop().unwrap();
        assert_eq!(stream.state(), ConnectionState::Stopped);
        assert!(stream.receive(&mut buffer).is_err());
    }

    #[test]
    fn fixed_protocol_retains_partial_frames() {
        let mut protocol = FixedLengthProtocol::new(4, ProtocolDirection::Read).unwrap();
        assert!(protocol.read(b"12").unwrap().is_empty());
        let packets = protocol.read(b"3456").unwrap();
        assert_eq!(packets, vec![b"1234".to_vec()]);
    }

    #[test]
    fn length_protocol_frames_demo_shape() {
        let mut protocol = LengthProtocol::new(32, 16, 7, ProtocolDirection::ReadWrite).unwrap();
        let mut packet = vec![0u8; 12];
        packet[4..6].copy_from_slice(&5u16.to_be_bytes());
        let packets = protocol.read(&packet).unwrap();
        assert_eq!(packets, vec![packet]);

        let packet = vec![0u8; 12];
        let framed = protocol.write(&packet).unwrap();
        assert_eq!(&framed[4..6], &5u16.to_be_bytes());
    }

    #[test]
    fn terminated_protocol_retains_delimiter_across_reads() {
        let mut protocol = TerminatedProtocol::new(b"\r\n", ProtocolDirection::ReadWrite).unwrap();
        assert!(protocol.read(b"hel").unwrap().is_empty());
        assert_eq!(
            protocol.read(b"lo\r\nnext").unwrap(),
            vec![b"hello\r\n".to_vec()]
        );
    }

    #[test]
    fn crc_protocol_round_trip_verifies_crc() {
        let mut protocol = CrcProtocol::new(CrcVariant::Crc16Ccitt, ProtocolDirection::ReadWrite);
        let framed = protocol.write(b"hello").unwrap();
        let payload = protocol.read(&framed).unwrap();
        assert_eq!(payload, vec![b"hello".to_vec()]);
    }

    #[test]
    fn override_protocol_masks_configured_bytes() {
        let mut protocol = OverrideProtocol::new(ProtocolDirection::ReadWrite);
        protocol.add_byte_override(0, 0xff, 0x42);
        assert_eq!(
            protocol.read(&[0x11, 0x22]).unwrap(),
            vec![b"\x42\x22".to_vec()]
        );
        assert_eq!(protocol.write(&[0x11, 0x22]).unwrap(), b"\x42\x22");
    }

    #[test]
    fn protocol_chain_preserves_read_and_write_order() {
        let mut chain = ProtocolChain::new();
        chain.push(Box::new(
            TerminatedProtocol::new(b"\r\n", ProtocolDirection::ReadWrite).unwrap(),
        ));
        chain.push(Box::new(OverrideProtocol::new(
            ProtocolDirection::ReadWrite,
        )));
        let packets = chain.read(b"abc\r\n").unwrap();
        assert_eq!(packets, vec![b"abc\r\n".to_vec()]);
        let output = chain.write(b"abc").unwrap();
        assert_eq!(output, b"abc\r\n");
    }

    #[test]
    fn ignore_protocol_keeps_target_packet_membership() {
        let protocol = IgnorePacketProtocol::new("INST", "ADCS");
        assert!(protocol.matches("inst", "adcs"));
        assert!(!protocol.matches("INST", "HEALTH_STATUS"));
    }

    #[test]
    fn interface_lifecycle_start_receive_send_and_stop() {
        let mut stream = InMemoryStream::new();
        stream.push_inbound(b"packet");
        let mut lifecycle = InterfaceLifecycle::new(interface_config()).unwrap();
        lifecycle
            .handle_command(InterfaceCommand::Start, &mut stream)
            .unwrap();
        let receive_events = lifecycle.poll_receive(&mut stream, 6).unwrap();
        assert!(receive_events
            .iter()
            .any(|event| matches!(event, InterfaceEvent::Received(bytes) if bytes == b"packet")));
        lifecycle.enqueue_send(b"command").unwrap();
        let send_events = lifecycle.poll_send(&mut stream).unwrap();
        assert!(send_events
            .iter()
            .any(|event| matches!(event, InterfaceEvent::Sent(bytes) if bytes == b"command")));
        lifecycle
            .handle_command(InterfaceCommand::Stop, &mut stream)
            .unwrap();
        assert_eq!(lifecycle.status().state, ConnectionState::Stopped);
    }

    #[test]
    fn interface_lifecycle_bounded_queue_and_cancellation() {
        let mut lifecycle = InterfaceLifecycle::new(interface_config()).unwrap();
        lifecycle.enqueue_send(b"1").unwrap();
        lifecycle.enqueue_send(b"2").unwrap();
        lifecycle.enqueue_send(b"3").unwrap();
        lifecycle.enqueue_send(b"4").unwrap();
        assert_eq!(
            lifecycle.enqueue_send(b"5").unwrap_err().kind,
            TransportErrorKind::InvalidConfiguration
        );
        lifecycle
            .handle_command(InterfaceCommand::Cancel, &mut InMemoryStream::new())
            .unwrap();
        assert!(lifecycle.is_cancelled());
        assert_eq!(lifecycle.send_queue_len(), 0);
        assert!(lifecycle.enqueue_send(b"blocked").is_err());
    }

    #[test]
    fn interface_lifecycle_rejects_invalid_configuration() {
        let mut config = interface_config();
        config.receive_queue_capacity = 0;
        assert_eq!(
            InterfaceLifecycle::new(config).unwrap_err().kind,
            TransportErrorKind::InvalidConfiguration
        );
    }

    #[test]
    fn protocol_residue_does_not_cross_packet_boundary() {
        let mut protocol = FixedLengthProtocol::new(4, ProtocolDirection::Read).unwrap();
        assert_eq!(protocol.read(b"abc").unwrap(), Vec::<Vec<u8>>::new());
        assert_eq!(
            protocol.read(b"defghi").unwrap(),
            vec![b"abcd".to_vec(), b"efgh".to_vec()]
        );
        assert_eq!(protocol.read(b"ij").unwrap(), Vec::<Vec<u8>>::new());
    }

    #[test]
    fn rejects_malformed_fixed_length_configuration() {
        assert_eq!(
            FixedLengthProtocol::new(0, ProtocolDirection::Read)
                .unwrap_err()
                .kind,
            TransportErrorKind::InvalidConfiguration
        );
    }

    #[test]
    fn rejects_malformed_length_configuration_and_negative_size() {
        assert_eq!(
            LengthProtocol::new(31, 16, 7, ProtocolDirection::Read)
                .unwrap_err()
                .kind,
            TransportErrorKind::InvalidConfiguration
        );
        let mut protocol = LengthProtocol::new(32, 16, -100, ProtocolDirection::Read).unwrap();
        let mut packet = vec![0u8; 12];
        packet[4..6].copy_from_slice(&1u16.to_be_bytes());
        assert_eq!(
            protocol.read(&packet).unwrap_err().kind,
            TransportErrorKind::InvalidFrame
        );
    }

    #[test]
    fn rejects_empty_terminated_delimiter_and_crc_mismatch() {
        assert_eq!(
            TerminatedProtocol::new([], ProtocolDirection::Read)
                .unwrap_err()
                .kind,
            TransportErrorKind::InvalidConfiguration
        );
        let mut protocol = CrcProtocol::new(CrcVariant::Crc16Ccitt, ProtocolDirection::Read);
        assert_eq!(
            protocol.read(b"hello\x00\x00").unwrap_err().kind,
            TransportErrorKind::InvalidFrame
        );
    }

    #[test]
    fn receive_timeout_does_not_enqueue_or_cancel() {
        struct TimeoutTransport;
        impl Transport for TimeoutTransport {
            fn state(&self) -> ConnectionState {
                ConnectionState::Connected
            }
            fn start(&mut self) -> TransportResult<()> {
                Ok(())
            }
            fn stop(&mut self) -> TransportResult<()> {
                Ok(())
            }
            fn reconnect(&mut self) -> TransportResult<()> {
                Ok(())
            }
            fn send(&mut self, _bytes: &[u8]) -> TransportResult<()> {
                Ok(())
            }
            fn receive(&mut self, _buffer: &mut [u8]) -> TransportResult<usize> {
                Err(TransportError::new(
                    TransportErrorKind::Timeout,
                    "read timed out",
                ))
            }
        }
        let mut transport = TimeoutTransport;
        let mut lifecycle = InterfaceLifecycle::new(interface_config()).unwrap();
        let events = lifecycle.poll_receive(&mut transport, 16).unwrap();
        assert!(events.is_empty());
        assert_eq!(lifecycle.receive_queue_len(), 0);
        assert!(!lifecycle.is_cancelled());
    }

    #[test]
    fn protocol_diagnostics_retain_source_location() {
        let location = SourceLocation {
            path: std::path::PathBuf::from("cmd_tlm_server.txt"),
            line: 31,
            column: 3,
        };
        let config = ProtocolConfig {
            name: "UnknownProtocol".to_string(),
            direction: ProtocolDirection::Read,
            arguments: Vec::new(),
            location: Some(location.clone()),
        };
        let error = match config.to_protocol() {
            Ok(_) => panic!("unknown protocol should fail"),
            Err(error) => error,
        };
        assert_eq!(error.location, Some(location));
        let diagnostic = error.diagnostic().expect("source diagnostic");
        assert_eq!(diagnostic.location.line, 31);
        assert_eq!(diagnostic.location.column, 3);
        assert!(diagnostic.message.contains("UnknownProtocol"));
    }

    #[test]
    fn interface_diagnostics_retain_source_location() {
        let location = SourceLocation {
            path: std::path::PathBuf::from("cmd_tlm_server.txt"),
            line: 4,
            column: 1,
        };
        let mut config = interface_config();
        config.name.clear();
        config.location = Some(location.clone());
        let error = config.validate().unwrap_err();
        assert_eq!(error.location, Some(location));
        assert_eq!(
            error.diagnostic().expect("source diagnostic").severity,
            DiagnosticSeverity::Error
        );
    }

    #[test]
    fn protocol_config_builds_supported_demo_protocols() {
        let length = ProtocolConfig {
            name: "LengthProtocol".to_string(),
            direction: ProtocolDirection::ReadWrite,
            arguments: vec!["32".to_string(), "16".to_string(), "7".to_string()],
            location: None,
        }
        .to_protocol()
        .unwrap();
        assert_eq!(length.status().name, "LengthProtocol");

        let ignore = ProtocolConfig {
            name: "IgnorePacketProtocol".to_string(),
            direction: ProtocolDirection::Read,
            arguments: vec!["INST".to_string(), "ADCS".to_string()],
            location: None,
        }
        .to_protocol()
        .unwrap();
        assert_eq!(ignore.status().name, "IgnorePacketProtocol");
    }
}

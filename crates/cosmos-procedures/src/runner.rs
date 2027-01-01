use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::{Component, Path, PathBuf},
};

use crate::{
    ipc::{
        self, BridgeError, BridgeErrorCode, CallbackOperation, HostRequest, HostResponse, IpcValue,
        LimitState, LimitsResponseContext, LimitsResponseDescriptor, NamedValue,
        ProcedureDescriptor, RequestId, ResponseOutcome, ServiceMessage, WireSourceLocation,
    },
    model::{
        CallbackId, ProcedureArgument, ProcedureCallback, ProcedureCallbackOutcome,
        ProcedureCommand, ProcedureCommandChecks, ProcedureControl, ProcedureDefinition,
        ProcedureDiagnostic, ProcedureDiagnosticCode, ProcedureEvent, ProcedureEventKind,
        ProcedureInputKind, ProcedureLimitState, ProcedureLimitsResponseContext,
        ProcedureLimitsResponseDefinition, ProcedureOutputStream, ProcedureRequestId,
        ProcedureRunId, ProcedureRunState, ProcedureTelemetryRepresentation,
        ProcedureTelemetrySelector, ProcedureValue,
    },
    process::{BridgeConfig, BridgeProcessError, RubyCompatSupervisor},
};

#[derive(Clone, Debug, PartialEq)]
pub struct ProcedureCallbackRequest {
    pub run_id: ProcedureRunId,
    pub callback_id: CallbackId,
    pub callback: ProcedureCallback,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ProcedureBridgeMessage {
    Response {
        request_id: ProcedureRequestId,
        response: ProcedureResponse,
    },
    Event(ProcedureEvent),
    CallbackRequested(ProcedureCallbackRequest),
}

#[derive(Clone, Debug, PartialEq)]
pub enum ProcedureResponse {
    Started {
        run_id: ProcedureRunId,
    },
    ControlAccepted {
        run_id: ProcedureRunId,
        state: ProcedureRunState,
    },
    LimitsResponseCompleted {
        run_id: ProcedureRunId,
        class_name: String,
        result: ProcedureValue,
    },
    Rejected(ProcedureDiagnostic),
}

#[derive(Clone, Debug)]
enum PendingRequest {
    Start(ProcedureRunId),
    Control(ProcedureRunId),
    LimitsResponse {
        run_id: ProcedureRunId,
        class_name: String,
    },
}

#[derive(Debug)]
struct RunProgress {
    last_sequence: u64,
    state: ProcedureRunState,
    supports_controls: bool,
    callback_ids: HashSet<u64>,
}

pub struct ProcedureBridge {
    supervisor: RubyCompatSupervisor,
    project_root: Option<PathBuf>,
    next_run_id: u64,
    configured_libraries: Vec<PathBuf>,
    allowed_limits_responses: HashMap<String, String>,
    pending_requests: HashMap<RequestId, PendingRequest>,
    runs: HashMap<ProcedureRunId, RunProgress>,
    pending_callbacks: HashSet<(ProcedureRunId, CallbackId)>,
}

impl ProcedureBridge {
    pub fn new(config: Option<BridgeConfig>) -> Self {
        let project_root = config.as_ref().map(|config| config.project_root.clone());
        let configured_libraries = config
            .as_ref()
            .map(|config| config.allowed_libraries.clone())
            .unwrap_or_default();
        Self {
            supervisor: RubyCompatSupervisor::new(config.clone()),
            project_root,
            next_run_id: 1,
            configured_libraries,
            allowed_limits_responses: HashMap::new(),
            pending_requests: HashMap::new(),
            runs: HashMap::new(),
            pending_callbacks: HashSet::new(),
        }
    }

    pub fn is_running(&self) -> bool {
        self.supervisor.is_running()
    }

    pub fn start(&mut self) -> Result<bool, BridgeProcessError> {
        self.supervisor.start()
    }

    pub fn restart(&mut self) -> Result<bool, BridgeProcessError> {
        let result = self.supervisor.restart();
        self.clear_session_state();
        result
    }

    pub fn shutdown(&mut self) -> Result<bool, BridgeProcessError> {
        let result = self.supervisor.shutdown();
        self.clear_session_state();
        result
    }

    pub fn allow_limits_response(
        &mut self,
        class_name: impl Into<String>,
        library_path: impl AsRef<Path>,
    ) -> Result<(), BridgeProcessError> {
        if self.supervisor.is_running() {
            return Err(BridgeProcessError::InvalidConfiguration(
                "limits-response allowlist must be configured before bridge startup".to_owned(),
            ));
        }
        let class_name = class_name.into();
        if class_name.trim().is_empty() {
            return Err(BridgeProcessError::InvalidConfiguration(
                "limits-response class name must not be empty".to_owned(),
            ));
        }
        if self.allowed_limits_responses.contains_key(&class_name) {
            return Err(BridgeProcessError::InvalidConfiguration(format!(
                "limits-response class {class_name:?} is already registered"
            )));
        }

        let project_root = self.project_root()?;
        let relative_path = project_relative_file(
            &project_root,
            library_path.as_ref(),
            "limits-response library",
        )?;
        let canonical_path = project_root.join(&relative_path);
        let configured = self
            .configured_libraries
            .iter()
            .map(|path| {
                path.canonicalize().map_err(|error| {
                    BridgeProcessError::InvalidConfiguration(format!(
                        "cannot resolve configured bridge library {}: {error}",
                        path.display()
                    ))
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        if !configured.contains(&canonical_path) {
            return Err(BridgeProcessError::InvalidConfiguration(format!(
                "limits-response library {} is not in the bridge library allowlist",
                canonical_path.display()
            )));
        }
        self.allowed_limits_responses
            .insert(class_name, relative_path);
        Ok(())
    }

    pub fn invoke_limits_response(
        &mut self,
        definition: &ProcedureLimitsResponseDefinition,
        context: ProcedureLimitsResponseContext,
    ) -> Result<Option<(ProcedureRunId, ProcedureRequestId)>, BridgeProcessError> {
        let project_root = self.project_root()?;
        let registered_library_path = self
            .allowed_limits_responses
            .get(&definition.class_name)
            .ok_or_else(|| {
                BridgeProcessError::ExtensionNotAllowlisted(definition.class_name.clone())
            })?;
        if context.target.trim().is_empty()
            || context.packet.trim().is_empty()
            || context.item.trim().is_empty()
        {
            return Err(protocol_error(
                "limits-response context target, packet, and item must not be empty",
            ));
        }
        let library_path = project_relative_file(
            &project_root,
            Path::new(registered_library_path),
            "limits-response",
        )?;
        if library_path != *registered_library_path {
            return Err(BridgeProcessError::InvalidConfiguration(format!(
                "limits-response library changed after registration: {registered_library_path}"
            )));
        }
        let location_path =
            project_relative_file(&project_root, &definition.location.path, "source location")?;
        if context.previous_state == context.current_state
            || !matches!(
                context.current_state,
                ProcedureLimitState::RedHigh | ProcedureLimitState::RedLow
            )
        {
            return Ok(None);
        }
        let run_id = self.next_generated_run_id("limits")?;
        let request_id = self
            .supervisor
            .send_request(HostRequest::InvokeLimitsResponse {
                run_id: run_id.as_str().to_owned(),
                extension: LimitsResponseDescriptor {
                    class_name: definition.class_name.clone(),
                    library_path,
                    arguments: definition.arguments.clone(),
                    location: WireSourceLocation {
                        path: location_path,
                        line: u32::try_from(definition.location.line).map_err(|_| {
                            protocol_error("extension source line exceeds the IPC limit")
                        })?,
                        column: u32::try_from(definition.location.column).map_err(|_| {
                            protocol_error("extension source column exceeds the IPC limit")
                        })?,
                    },
                },
                context: LimitsResponseContext {
                    target: context.target,
                    packet: context.packet,
                    item: context.item,
                    previous_state: context.previous_state.into(),
                    current_state: context.current_state.into(),
                    value: context.value.map(value_to_ipc),
                },
            })?;
        self.runs.insert(
            run_id.clone(),
            RunProgress {
                last_sequence: 0,
                state: ProcedureRunState::Starting,
                supports_controls: false,
                callback_ids: HashSet::new(),
            },
        );
        self.pending_requests.insert(
            request_id,
            PendingRequest::LimitsResponse {
                run_id: run_id.clone(),
                class_name: definition.class_name.clone(),
            },
        );
        Ok(Some((run_id, ProcedureRequestId(request_id.0))))
    }

    pub fn start_procedure(
        &mut self,
        definition: &ProcedureDefinition,
        arguments: Vec<ProcedureArgument>,
    ) -> Result<(ProcedureRunId, ProcedureRequestId), BridgeProcessError> {
        let project_root = self.project_root()?;
        if definition.id.as_str().trim().is_empty() || definition.name.trim().is_empty() {
            return Err(protocol_error("procedure ID and name must not be empty"));
        }
        let arguments = arguments
            .into_iter()
            .map(|argument| NamedValue {
                name: argument.name,
                value: value_to_ipc(argument.value),
            })
            .collect::<Vec<_>>();
        validate_named_values(&arguments)?;
        let path = project_relative_file(&project_root, &definition.path, "procedure")?;
        let location_path =
            project_relative_file(&project_root, &definition.location.path, "source location")?;
        let location = WireSourceLocation {
            path: location_path,
            line: u32::try_from(definition.location.line)
                .map_err(|_| protocol_error("procedure source line exceeds the IPC limit"))?,
            column: u32::try_from(definition.location.column)
                .map_err(|_| protocol_error("procedure source column exceeds the IPC limit"))?,
        };
        let run_id = self.next_generated_run_id("procedure")?;
        let request_id = self.supervisor.send_request(HostRequest::StartProcedure {
            run_id: run_id.as_str().to_owned(),
            procedure: ProcedureDescriptor {
                procedure_id: definition.id.as_str().to_owned(),
                name: definition.name.clone(),
                target: definition.target.clone(),
                path,
                location,
            },
            arguments,
        })?;
        self.runs.insert(
            run_id.clone(),
            RunProgress {
                last_sequence: 0,
                state: ProcedureRunState::Starting,
                supports_controls: true,
                callback_ids: HashSet::new(),
            },
        );
        self.pending_requests
            .insert(request_id, PendingRequest::Start(run_id.clone()));
        Ok((run_id, ProcedureRequestId(request_id.0)))
    }

    pub fn control_procedure(
        &mut self,
        run_id: &ProcedureRunId,
        control: ProcedureControl,
    ) -> Result<ProcedureRequestId, BridgeProcessError> {
        let run = self
            .runs
            .get(run_id)
            .ok_or_else(|| protocol_error("cannot control an unknown procedure run"))?;
        if !run.supports_controls {
            return Err(protocol_error(
                "controls are unsupported while a limits response is running",
            ));
        }
        match control {
            ProcedureControl::Pause if run.state != ProcedureRunState::Running => {
                return Err(protocol_error("pause requires a running procedure"));
            }
            ProcedureControl::Continue | ProcedureControl::Resume
                if run.state != ProcedureRunState::Paused =>
            {
                return Err(protocol_error(
                    "continue and resume require a paused procedure",
                ));
            }
            ProcedureControl::Stop
            | ProcedureControl::Pause
            | ProcedureControl::Continue
            | ProcedureControl::Resume => {}
        }
        let request_id = self
            .supervisor
            .send_request(HostRequest::ControlProcedure {
                run_id: run_id.as_str().to_owned(),
                control: control.into(),
            })?;
        self.pending_requests
            .insert(request_id, PendingRequest::Control(run_id.clone()));
        Ok(ProcedureRequestId(request_id.0))
    }

    pub fn receive(
        &mut self,
        timeout: std::time::Duration,
    ) -> Result<ProcedureBridgeMessage, BridgeProcessError> {
        let message = self.supervisor.receive_message(timeout)?;
        match message {
            ServiceMessage::Response {
                request_id,
                outcome,
            } => {
                let response = self.handle_response(request_id, outcome)?;
                Ok(ProcedureBridgeMessage::Response {
                    request_id: ProcedureRequestId(request_id.0),
                    response,
                })
            }
            ServiceMessage::Event {
                run_id,
                sequence,
                event,
            } => {
                let run_id = ProcedureRunId::new(run_id);
                let event = self.handle_event(run_id, sequence, event)?;
                Ok(ProcedureBridgeMessage::Event(event))
            }
            ServiceMessage::CallbackRequest {
                run_id,
                callback_id,
                operation,
            } => {
                let run_id = ProcedureRunId::new(run_id);
                let callback = callback_from_ipc(operation)?;
                let run = self
                    .runs
                    .get_mut(&run_id)
                    .ok_or_else(|| protocol_error("callback refers to an unknown run"))?;
                if run.state.is_terminal() {
                    return Err(protocol_error(
                        "callback refers to a terminal procedure run",
                    ));
                }
                if !run.callback_ids.insert(callback_id.0) {
                    return Err(protocol_error("duplicate callback ID in procedure run"));
                }
                let callback_id = CallbackId(callback_id.0);
                self.pending_callbacks.insert((run_id.clone(), callback_id));
                Ok(ProcedureBridgeMessage::CallbackRequested(
                    ProcedureCallbackRequest {
                        run_id,
                        callback_id,
                        callback,
                    },
                ))
            }
        }
    }

    pub fn respond_to_callback(
        &mut self,
        request: &ProcedureCallbackRequest,
        outcome: ProcedureCallbackOutcome,
    ) -> Result<(), BridgeProcessError> {
        let key = (request.run_id.clone(), request.callback_id);
        if !self.pending_callbacks.contains(&key) {
            return Err(protocol_error(
                "callback response does not match a pending callback",
            ));
        }
        let outcome = callback_outcome_to_ipc(outcome, self.project_root()?)?;
        self.supervisor.send_callback_response(
            request.run_id.as_str().to_owned(),
            ipc::CallbackId(request.callback_id.0),
            outcome,
        )?;
        self.pending_callbacks.remove(&key);
        Ok(())
    }

    pub fn dispatch_callback(
        &mut self,
        request: &ProcedureCallbackRequest,
        capabilities: &mut impl ProcedureCapabilityProvider,
    ) -> Result<(), BridgeProcessError> {
        let outcome = capabilities.invoke(&request.run_id, &request.callback);
        let outcome = validate_callback_outcome(&request.callback, outcome);
        self.respond_to_callback(request, outcome)
    }

    fn project_root(&self) -> Result<PathBuf, BridgeProcessError> {
        self.project_root
            .as_ref()
            .ok_or(BridgeProcessError::NotRunning)
            .and_then(|path| canonical_directory(path))
    }

    fn handle_response(
        &mut self,
        request_id: RequestId,
        outcome: ResponseOutcome,
    ) -> Result<ProcedureResponse, BridgeProcessError> {
        let pending = self
            .pending_requests
            .remove(&request_id)
            .ok_or_else(|| protocol_error("service returned an unknown request ID"))?;
        let terminal_run = match &pending {
            PendingRequest::Start(run_id) | PendingRequest::LimitsResponse { run_id, .. } => {
                Some(run_id.clone())
            }
            PendingRequest::Control(_) => None,
        };
        match outcome {
            ResponseOutcome::Rejected(error) => {
                if let Some(run_id) = terminal_run {
                    self.remove_run(&run_id);
                }
                Ok(ProcedureResponse::Rejected(diagnostic_from_error(
                    error,
                    &self.project_root()?,
                )?))
            }
            ResponseOutcome::Accepted(response) => {
                let result = match (&pending, response) {
                    (
                        PendingRequest::Start(expected_run_id),
                        HostResponse::ProcedureStarted { run_id },
                    ) if run_id == expected_run_id.as_str() => Some(ProcedureResponse::Started {
                        run_id: expected_run_id.clone(),
                    }),
                    (
                        PendingRequest::Control(expected_run_id),
                        HostResponse::ControlAccepted { run_id, state },
                    ) if run_id == expected_run_id.as_str() => {
                        Some(ProcedureResponse::ControlAccepted {
                            run_id: expected_run_id.clone(),
                            state: state.into(),
                        })
                    }
                    (
                        PendingRequest::LimitsResponse {
                            run_id: expected_run_id,
                            class_name: expected_class_name,
                        },
                        HostResponse::LimitsResponseCompleted {
                            run_id,
                            class_name,
                            result,
                        },
                    ) if run_id == expected_run_id.as_str()
                        && class_name == expected_class_name.as_str() =>
                    {
                        self.remove_run(expected_run_id);
                        Some(ProcedureResponse::LimitsResponseCompleted {
                            run_id: expected_run_id.clone(),
                            class_name,
                            result: value_from_ipc(result),
                        })
                    }
                    _ => None,
                };
                match result {
                    Some(response) => Ok(response),
                    None => {
                        if let Some(run_id) = terminal_run {
                            self.remove_run(&run_id);
                        }
                        Err(protocol_error(
                            "extension or procedure response does not match its request",
                        ))
                    }
                }
            }
        }
    }

    fn handle_event(
        &mut self,
        run_id: ProcedureRunId,
        sequence: u64,
        event: ipc::ProcedureEvent,
    ) -> Result<ProcedureEvent, BridgeProcessError> {
        let project_root = self.project_root()?;
        let run = self
            .runs
            .get_mut(&run_id)
            .ok_or_else(|| protocol_error("event refers to an unknown procedure run"))?;
        let expected_sequence = run
            .last_sequence
            .checked_add(1)
            .ok_or_else(|| protocol_error("procedure event sequence is exhausted"))?;
        if sequence != expected_sequence {
            return Err(protocol_error(format!(
                "procedure event sequence {sequence} is out of order; expected {expected_sequence}"
            )));
        }
        if run.state.is_terminal() {
            return Err(protocol_error(
                "service emitted an event after the procedure run terminated",
            ));
        }
        let kind = match event {
            ipc::ProcedureEvent::StateChanged(state) => {
                let state: ProcedureRunState = state.into();
                if (state.is_terminal() && state != ProcedureRunState::Cancelled)
                    || !valid_transition(run.state, state)
                {
                    return Err(protocol_error(format!(
                        "invalid procedure state transition from {:?} to {:?}",
                        run.state, state
                    )));
                }
                run.state = state;
                ProcedureEventKind::StateChanged(state)
            }
            ipc::ProcedureEvent::Output { stream, text } => ProcedureEventKind::Output {
                stream: stream.into(),
                text,
            },
            ipc::ProcedureEvent::Completed => {
                run.state = ProcedureRunState::Completed;
                ProcedureEventKind::Completed
            }
            ipc::ProcedureEvent::Failed(error) => {
                run.state = ProcedureRunState::Failed;
                ProcedureEventKind::Failed(diagnostic_from_error(error, &project_root)?)
            }
        };
        run.last_sequence = sequence;
        if run.state.is_terminal() {
            self.pending_callbacks
                .retain(|(pending_run, _)| pending_run != &run_id);
        }
        Ok(ProcedureEvent {
            run_id,
            sequence,
            kind,
        })
    }

    fn clear_session_state(&mut self) {
        self.pending_requests.clear();
        self.runs.clear();
        self.pending_callbacks.clear();
    }

    fn remove_run(&mut self, run_id: &ProcedureRunId) {
        self.runs.remove(run_id);
        self.pending_callbacks
            .retain(|(pending_run, _)| pending_run != run_id);
    }

    fn next_generated_run_id(&mut self, kind: &str) -> Result<ProcedureRunId, BridgeProcessError> {
        let value = self.next_run_id;
        self.next_run_id = self
            .next_run_id
            .checked_add(1)
            .ok_or(BridgeProcessError::RunIdExhausted)?;
        Ok(ProcedureRunId::new(format!(
            "{kind}-{}-{value}",
            std::process::id()
        )))
    }
}

pub trait ProcedureCapabilityProvider {
    fn invoke(
        &mut self,
        run_id: &ProcedureRunId,
        callback: &ProcedureCallback,
    ) -> ProcedureCallbackOutcome {
        let _ = (run_id, callback);
        ProcedureCallbackOutcome::Failed(ProcedureDiagnostic {
            code: ProcedureDiagnosticCode::UnsupportedOperation,
            message: "procedure callback capability is not implemented by this host".to_owned(),
            location: None,
            ruby_backtrace: Vec::new(),
        })
    }
}

fn callback_from_ipc(
    operation: CallbackOperation,
) -> Result<ProcedureCallback, BridgeProcessError> {
    let callback = match operation {
        CallbackOperation::Ask { prompt, input_kind } => ProcedureCallback::Ask {
            prompt,
            input_kind: input_kind.into(),
        },
        CallbackOperation::MessageBox {
            title,
            message,
            choices,
        } => {
            if choices.is_empty()
                || choices.iter().any(|choice| choice.trim().is_empty())
                || choices.iter().collect::<HashSet<_>>().len() != choices.len()
            {
                return Err(protocol_error(
                    "message-box callback choices must be non-empty and unique",
                ));
            }
            ProcedureCallback::MessageBox {
                title,
                message,
                choices,
            }
        }
        CallbackOperation::Prompt { message } => ProcedureCallback::Prompt { message },
        CallbackOperation::Command {
            target,
            command,
            parameters,
            raw,
            checks,
        } => {
            if target.trim().is_empty() || command.trim().is_empty() {
                return Err(protocol_error(
                    "command callback target and name must not be empty",
                ));
            }
            let parameters = named_values_to_map(parameters)?;
            ProcedureCallback::Command(ProcedureCommand {
                target,
                command,
                parameters,
                raw,
                checks: ProcedureCommandChecks {
                    range: checks.range,
                    hazardous: checks.hazardous,
                },
            })
        }
        CallbackOperation::Telemetry {
            target,
            packet,
            item,
            representation,
        } => ProcedureCallback::Telemetry(ProcedureTelemetrySelector {
            target: {
                if target.trim().is_empty() || packet.trim().is_empty() || item.trim().is_empty() {
                    return Err(protocol_error(
                        "telemetry callback target, packet, and item must not be empty",
                    ));
                }
                target
            },
            packet,
            item,
            representation: representation.into(),
        }),
        CallbackOperation::WaitCheck {
            expression,
            timeout_ms,
        } => {
            if expression.trim().is_empty() {
                return Err(protocol_error("wait-check expression must not be empty"));
            }
            ProcedureCallback::WaitCheck {
                expression,
                timeout_ms,
            }
        }
    };
    Ok(callback)
}

fn validate_callback_outcome(
    callback: &ProcedureCallback,
    outcome: ProcedureCallbackOutcome,
) -> ProcedureCallbackOutcome {
    let valid = match (&outcome, callback) {
        (ProcedureCallbackOutcome::Cancelled | ProcedureCallbackOutcome::Failed(_), _) => true,
        (ProcedureCallbackOutcome::Value(value), ProcedureCallback::Ask { input_kind, .. }) => {
            match input_kind {
                ProcedureInputKind::Any => true,
                ProcedureInputKind::Number => {
                    matches!(value, ProcedureValue::Integer(_))
                        || matches!(value, ProcedureValue::Number(number) if number.is_finite())
                }
                ProcedureInputKind::String => matches!(value, ProcedureValue::String(_)),
            }
        }
        (
            ProcedureCallbackOutcome::Value(ProcedureValue::String(choice)),
            ProcedureCallback::MessageBox { choices, .. },
        ) => choices.contains(choice),
        (
            ProcedureCallbackOutcome::Acknowledged,
            ProcedureCallback::Prompt { .. } | ProcedureCallback::Command(_),
        ) => true,
        (
            ProcedureCallbackOutcome::Value(_),
            ProcedureCallback::Command(_) | ProcedureCallback::Telemetry(_),
        ) => true,
        (
            ProcedureCallbackOutcome::Value(ProcedureValue::Boolean(_)),
            ProcedureCallback::WaitCheck { .. },
        ) => true,
        _ => false,
    };
    if valid {
        outcome
    } else {
        ProcedureCallbackOutcome::Failed(ProcedureDiagnostic {
            code: ProcedureDiagnosticCode::CallbackRejected,
            message: "host capability returned a value incompatible with the callback".to_owned(),
            location: None,
            ruby_backtrace: Vec::new(),
        })
    }
}

fn callback_outcome_to_ipc(
    outcome: ProcedureCallbackOutcome,
    project_root: PathBuf,
) -> Result<ipc::CallbackOutcome, BridgeProcessError> {
    Ok(match outcome {
        ProcedureCallbackOutcome::Value(value) => ipc::CallbackOutcome::Value(value_to_ipc(value)),
        ProcedureCallbackOutcome::Acknowledged => ipc::CallbackOutcome::Acknowledged,
        ProcedureCallbackOutcome::Cancelled => ipc::CallbackOutcome::Cancelled,
        ProcedureCallbackOutcome::Failed(diagnostic) => {
            ipc::CallbackOutcome::Failed(error_from_diagnostic(diagnostic, &project_root)?)
        }
    })
}

fn error_from_diagnostic(
    diagnostic: ProcedureDiagnostic,
    project_root: &Path,
) -> Result<BridgeError, BridgeProcessError> {
    let location = diagnostic
        .location
        .as_ref()
        .map(|location| {
            Ok(WireSourceLocation {
                path: project_relative_file(project_root, &location.path, "diagnostic")?,
                line: u32::try_from(location.line)
                    .map_err(|_| protocol_error("diagnostic line exceeds the IPC limit"))?,
                column: u32::try_from(location.column)
                    .map_err(|_| protocol_error("diagnostic column exceeds the IPC limit"))?,
            })
        })
        .transpose()?;
    Ok(BridgeError {
        code: diagnostic.code.into(),
        message: diagnostic.message,
        location,
        ruby_backtrace: diagnostic.ruby_backtrace,
    })
}

fn diagnostic_from_error(
    error: BridgeError,
    project_root: &Path,
) -> Result<ProcedureDiagnostic, BridgeProcessError> {
    let location = error
        .location
        .map(|location| {
            if location.path.contains('\\') {
                return Err(protocol_error(
                    "diagnostic location must use project-relative forward slashes",
                ));
            }
            let path = Path::new(&location.path);
            if path.is_absolute()
                || path
                    .components()
                    .any(|component| !matches!(component, Component::Normal(_)))
            {
                return Err(protocol_error(
                    "diagnostic location must be a normalized project-relative path",
                ));
            }
            let path = project_relative_file(project_root, path, "diagnostic")?;
            Ok(cosmos_config::SourceLocation {
                path: PathBuf::from(path),
                line: location.line as usize,
                column: location.column as usize,
            })
        })
        .transpose()?;
    Ok(ProcedureDiagnostic {
        code: error.code.into(),
        message: error.message,
        location,
        ruby_backtrace: error.ruby_backtrace,
    })
}

fn value_to_ipc(value: ProcedureValue) -> IpcValue {
    match value {
        ProcedureValue::Null => IpcValue::Null,
        ProcedureValue::Boolean(value) => IpcValue::Boolean(value),
        ProcedureValue::Integer(value) => IpcValue::Integer(value),
        ProcedureValue::Number(value) if value.is_nan() => {
            IpcValue::NonFiniteNumber(ipc::NonFiniteNumber::NotANumber)
        }
        ProcedureValue::Number(value) if value == f64::INFINITY => {
            IpcValue::NonFiniteNumber(ipc::NonFiniteNumber::PositiveInfinity)
        }
        ProcedureValue::Number(value) if value == f64::NEG_INFINITY => {
            IpcValue::NonFiniteNumber(ipc::NonFiniteNumber::NegativeInfinity)
        }
        ProcedureValue::Number(value) => IpcValue::Number(value),
        ProcedureValue::String(value) => IpcValue::String(value),
        ProcedureValue::Array(values) => {
            IpcValue::Array(values.into_iter().map(value_to_ipc).collect())
        }
        ProcedureValue::Object(values) => IpcValue::Object(
            values
                .into_iter()
                .map(|(key, value)| (key, value_to_ipc(value)))
                .collect(),
        ),
    }
}

fn value_from_ipc(value: IpcValue) -> ProcedureValue {
    match value {
        IpcValue::Null => ProcedureValue::Null,
        IpcValue::Boolean(value) => ProcedureValue::Boolean(value),
        IpcValue::Integer(value) => ProcedureValue::Integer(value),
        IpcValue::Number(value) => ProcedureValue::Number(value),
        IpcValue::NonFiniteNumber(value) => ProcedureValue::Number(match value {
            ipc::NonFiniteNumber::NotANumber => f64::NAN,
            ipc::NonFiniteNumber::PositiveInfinity => f64::INFINITY,
            ipc::NonFiniteNumber::NegativeInfinity => f64::NEG_INFINITY,
        }),
        IpcValue::String(value) => ProcedureValue::String(value),
        IpcValue::Array(values) => {
            ProcedureValue::Array(values.into_iter().map(value_from_ipc).collect())
        }
        IpcValue::Object(values) => ProcedureValue::Object(
            values
                .into_iter()
                .map(|(key, value)| (key, value_from_ipc(value)))
                .collect(),
        ),
    }
}

fn named_values_to_map(
    values: Vec<NamedValue>,
) -> Result<BTreeMap<String, ProcedureValue>, BridgeProcessError> {
    let mut result = BTreeMap::new();
    for NamedValue { name, value } in values {
        if name.trim().is_empty() || result.insert(name.clone(), value_from_ipc(value)).is_some() {
            return Err(protocol_error(
                "callback parameters must have unique, non-empty names",
            ));
        }
    }
    Ok(result)
}

fn validate_named_values(values: &[NamedValue]) -> Result<(), BridgeProcessError> {
    let mut names = HashSet::new();
    for value in values {
        if value.name.trim().is_empty() || !names.insert(value.name.as_str()) {
            return Err(protocol_error(
                "procedure arguments must have unique, non-empty names",
            ));
        }
    }
    Ok(())
}

fn project_relative_file(
    project_root: &Path,
    path: &Path,
    description: &str,
) -> Result<String, BridgeProcessError> {
    if !path.is_absolute()
        && path
            .components()
            .any(|component| matches!(component, Component::ParentDir | Component::Prefix(_)))
    {
        return Err(protocol_error(format!(
            "{description} path contains traversal components"
        )));
    }
    let candidate = if path.is_absolute() {
        path.to_path_buf()
    } else {
        project_root.join(path)
    };
    let canonical = candidate.canonicalize().map_err(|error| {
        protocol_error(format!(
            "cannot resolve {description} path {}: {error}",
            candidate.display()
        ))
    })?;
    if !canonical.starts_with(project_root) || !canonical.is_file() {
        return Err(protocol_error(format!(
            "{description} path is not a project file: {}",
            canonical.display()
        )));
    }
    let relative = canonical
        .strip_prefix(project_root)
        .map_err(|_| protocol_error(format!("{description} path escapes the project root")))?;
    let relative = relative
        .to_str()
        .ok_or_else(|| protocol_error(format!("{description} path is not valid UTF-8")))?;
    Ok(relative.replace('\\', "/"))
}

fn canonical_directory(path: &Path) -> Result<PathBuf, BridgeProcessError> {
    let canonical = path.canonicalize().map_err(|error| {
        BridgeProcessError::InvalidConfiguration(format!(
            "cannot resolve project root {}: {error}",
            path.display()
        ))
    })?;
    if !canonical.is_dir() {
        return Err(BridgeProcessError::InvalidConfiguration(format!(
            "project root is not a directory: {}",
            canonical.display()
        )));
    }
    Ok(canonical)
}

fn valid_transition(from: ProcedureRunState, to: ProcedureRunState) -> bool {
    use ProcedureRunState::{Cancelled, Completed, Failed, Paused, Running, Starting};
    if from == to {
        return !from.is_terminal();
    }
    match from {
        Starting => matches!(to, Running | Paused | Completed | Failed | Cancelled),
        Running => matches!(to, Paused | Completed | Failed | Cancelled),
        Paused => matches!(to, Running | Completed | Failed | Cancelled),
        Completed | Failed | Cancelled => false,
    }
}

fn protocol_error(message: impl Into<String>) -> BridgeProcessError {
    BridgeProcessError::Protocol(message.into())
}

impl From<ipc::ProcedureControl> for ProcedureControl {
    fn from(value: ipc::ProcedureControl) -> Self {
        match value {
            ipc::ProcedureControl::Continue => Self::Continue,
            ipc::ProcedureControl::Pause => Self::Pause,
            ipc::ProcedureControl::Resume => Self::Resume,
            ipc::ProcedureControl::Stop => Self::Stop,
        }
    }
}

impl From<ProcedureControl> for ipc::ProcedureControl {
    fn from(value: ProcedureControl) -> Self {
        match value {
            ProcedureControl::Continue => Self::Continue,
            ProcedureControl::Pause => Self::Pause,
            ProcedureControl::Resume => Self::Resume,
            ProcedureControl::Stop => Self::Stop,
        }
    }
}

impl From<ipc::ProcedureRunState> for ProcedureRunState {
    fn from(value: ipc::ProcedureRunState) -> Self {
        match value {
            ipc::ProcedureRunState::Starting => Self::Starting,
            ipc::ProcedureRunState::Running => Self::Running,
            ipc::ProcedureRunState::Paused => Self::Paused,
            ipc::ProcedureRunState::Completed => Self::Completed,
            ipc::ProcedureRunState::Failed => Self::Failed,
            ipc::ProcedureRunState::Cancelled => Self::Cancelled,
        }
    }
}

impl From<ipc::OutputStream> for ProcedureOutputStream {
    fn from(value: ipc::OutputStream) -> Self {
        match value {
            ipc::OutputStream::StandardOutput => Self::StandardOutput,
            ipc::OutputStream::StandardError => Self::StandardError,
            ipc::OutputStream::Log => Self::Log,
        }
    }
}

impl From<ProcedureLimitState> for LimitState {
    fn from(value: ProcedureLimitState) -> Self {
        match value {
            ProcedureLimitState::Blue => Self::Blue,
            ProcedureLimitState::Green => Self::Green,
            ProcedureLimitState::YellowLow => Self::YellowLow,
            ProcedureLimitState::YellowHigh => Self::YellowHigh,
            ProcedureLimitState::RedLow => Self::RedLow,
            ProcedureLimitState::RedHigh => Self::RedHigh,
            ProcedureLimitState::Stale => Self::Stale,
            ProcedureLimitState::Disabled => Self::Disabled,
        }
    }
}

impl From<ipc::InputKind> for ProcedureInputKind {
    fn from(value: ipc::InputKind) -> Self {
        match value {
            ipc::InputKind::Any => Self::Any,
            ipc::InputKind::Number => Self::Number,
            ipc::InputKind::String => Self::String,
        }
    }
}

impl From<ipc::TelemetryRepresentation> for ProcedureTelemetryRepresentation {
    fn from(value: ipc::TelemetryRepresentation) -> Self {
        match value {
            ipc::TelemetryRepresentation::Raw => Self::Raw,
            ipc::TelemetryRepresentation::Converted => Self::Converted,
            ipc::TelemetryRepresentation::Formatted => Self::Formatted,
        }
    }
}

impl From<BridgeErrorCode> for ProcedureDiagnosticCode {
    fn from(value: BridgeErrorCode) -> Self {
        match value {
            BridgeErrorCode::ProtocolVersionMismatch
            | BridgeErrorCode::InvalidMessage
            | BridgeErrorCode::MessageTooLarge => Self::ProtocolFailure,
            BridgeErrorCode::InvalidRequest | BridgeErrorCode::ProcedureNotFound => {
                Self::InvalidDefinition
            }
            BridgeErrorCode::UnsupportedOperation => Self::UnsupportedOperation,
            BridgeErrorCode::CallbackRejected => Self::CallbackRejected,
            BridgeErrorCode::PermissionDenied => Self::PermissionDenied,
            BridgeErrorCode::ExecutionFailed | BridgeErrorCode::Internal => Self::ExecutionFailure,
            BridgeErrorCode::TimedOut => Self::TimedOut,
            BridgeErrorCode::Cancelled => Self::Cancelled,
        }
    }
}

impl From<ProcedureDiagnosticCode> for BridgeErrorCode {
    fn from(value: ProcedureDiagnosticCode) -> Self {
        match value {
            ProcedureDiagnosticCode::InvalidDefinition => Self::InvalidRequest,
            ProcedureDiagnosticCode::UnsupportedOperation => Self::UnsupportedOperation,
            ProcedureDiagnosticCode::CallbackRejected => Self::CallbackRejected,
            ProcedureDiagnosticCode::PermissionDenied => Self::PermissionDenied,
            ProcedureDiagnosticCode::BridgeUnavailable => Self::Internal,
            ProcedureDiagnosticCode::ProtocolFailure => Self::InvalidMessage,
            ProcedureDiagnosticCode::ExecutionFailure => Self::ExecutionFailed,
            ProcedureDiagnosticCode::TimedOut => Self::TimedOut,
            ProcedureDiagnosticCode::Cancelled => Self::Cancelled,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limits_response_fixture() -> (PathBuf, BridgeConfig, ProcedureLimitsResponseDefinition) {
        let root = std::env::temp_dir().join(format!(
            "cosmos-procedure-limits-test-{}",
            std::process::id()
        ));
        let project_root = root.join("project");
        let application_root = root.join("application");
        let library_path = project_root
            .join("targets")
            .join("INST")
            .join("lib")
            .join("example_limits_response.rb");
        let declaration_path = project_root
            .join("targets")
            .join("INST")
            .join("cmd_tlm")
            .join("inst_tlm.txt");
        std::fs::create_dir_all(library_path.parent().expect("library parent"))
            .expect("limits library directory");
        std::fs::create_dir_all(declaration_path.parent().expect("declaration parent"))
            .expect("limits declaration directory");
        std::fs::create_dir_all(&application_root).expect("application directory");
        std::fs::write(&library_path, b"# limits response").expect("limits library");
        std::fs::write(
            &declaration_path,
            b"LIMITS_RESPONSE example_limits_response.rb",
        )
        .expect("limits declaration");
        let ruby_executable = application_root.join("ruby");
        let service_entrypoint = application_root.join("bridge.rb");
        std::fs::write(&ruby_executable, b"ruby").expect("ruby executable placeholder");
        std::fs::write(&service_entrypoint, b"# service").expect("service placeholder");
        let config = BridgeConfig {
            ruby_executable,
            service_entrypoint,
            required_runtime: crate::process::RubyRuntimeVersion { major: 2, minor: 5 },
            project_root: project_root.clone(),
            allowed_libraries: vec![library_path.clone()],
            read_roots: Vec::new(),
            write_roots: Vec::new(),
            environment: Default::default(),
            runtime_probe_timeout: std::time::Duration::from_secs(1),
            startup_timeout: std::time::Duration::from_secs(1),
            io_timeout: std::time::Duration::from_secs(1),
            shutdown_timeout: std::time::Duration::from_secs(1),
        };
        let definition = ProcedureLimitsResponseDefinition {
            class_name: "example_limits_response.rb".to_owned(),
            arguments: vec!["custom setting".to_owned()],
            location: cosmos_config::SourceLocation {
                path: declaration_path
                    .strip_prefix(&project_root)
                    .expect("relative declaration path")
                    .to_path_buf(),
                line: 11,
                column: 5,
            },
        };
        (root, config, definition)
    }

    #[test]
    fn callback_values_round_trip_including_non_finite_numbers() {
        let value = ProcedureValue::Object(BTreeMap::from([
            ("finite".to_owned(), ProcedureValue::Number(1.25)),
            ("not_a_number".to_owned(), ProcedureValue::Number(f64::NAN)),
            ("positive".to_owned(), ProcedureValue::Number(f64::INFINITY)),
            (
                "negative".to_owned(),
                ProcedureValue::Number(f64::NEG_INFINITY),
            ),
        ]));

        let decoded = value_from_ipc(value_to_ipc(value.clone()));
        let ProcedureValue::Object(decoded) = decoded else {
            panic!("expected object");
        };
        assert_eq!(decoded["finite"], ProcedureValue::Number(1.25));
        assert!(matches!(
            decoded["not_a_number"],
            ProcedureValue::Number(value) if value.is_nan()
        ));
        assert_eq!(decoded["positive"], ProcedureValue::Number(f64::INFINITY));
        assert_eq!(
            decoded["negative"],
            ProcedureValue::Number(f64::NEG_INFINITY)
        );
    }

    #[test]
    fn callback_results_must_match_the_typed_operation() {
        let callback = ProcedureCallback::MessageBox {
            title: None,
            message: "Continue?".to_owned(),
            choices: vec!["Yes".to_owned(), "No".to_owned()],
        };
        let invalid = validate_callback_outcome(
            &callback,
            ProcedureCallbackOutcome::Value(ProcedureValue::String("Maybe".to_owned())),
        );

        assert!(matches!(
            invalid,
            ProcedureCallbackOutcome::Failed(ProcedureDiagnostic {
                code: ProcedureDiagnosticCode::CallbackRejected,
                ..
            })
        ));
    }

    #[test]
    fn source_locations_and_procedure_paths_must_remain_inside_project_root() {
        let root =
            std::env::temp_dir().join(format!("cosmos-procedure-path-test-{}", std::process::id()));
        let project = root.join("project");
        let outside = root.join("outside.rb");
        std::fs::create_dir_all(&project).expect("project directory");
        std::fs::write(project.join("procedure.rb"), b"# procedure").expect("procedure file");
        std::fs::write(&outside, b"# outside").expect("outside file");
        let canonical_root = canonical_directory(&project).expect("canonical project root");

        assert_eq!(
            project_relative_file(&canonical_root, Path::new("procedure.rb"), "procedure")
                .expect("project procedure path"),
            "procedure.rb"
        );
        assert!(
            project_relative_file(&canonical_root, Path::new("../outside.rb"), "procedure")
                .is_err()
        );
        assert!(project_relative_file(&canonical_root, &outside, "procedure").is_err());

        std::fs::remove_dir_all(root).expect("remove test tree");
    }

    #[test]
    fn state_transitions_reject_resume_without_a_pause() {
        assert!(valid_transition(
            ProcedureRunState::Running,
            ProcedureRunState::Paused
        ));
        assert!(valid_transition(
            ProcedureRunState::Running,
            ProcedureRunState::Cancelled
        ));
        assert!(!valid_transition(
            ProcedureRunState::Running,
            ProcedureRunState::Starting
        ));
        assert!(!valid_transition(
            ProcedureRunState::Completed,
            ProcedureRunState::Running
        ));
    }

    #[test]
    fn event_stream_requires_contiguous_sequences_and_keeps_failure_context() {
        let project_root = std::env::temp_dir().join(format!(
            "cosmos-procedure-event-test-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(project_root.join("INST/procedures"))
            .expect("procedure source directory");
        std::fs::write(
            project_root.join("INST/procedures/checks.rb"),
            b"# procedure source",
        )
        .expect("procedure source file");
        let run_id = ProcedureRunId::new("run-1");
        let mut bridge = ProcedureBridge::new(None);
        bridge.project_root = Some(canonical_directory(&project_root).expect("project root"));
        bridge.runs.insert(
            run_id.clone(),
            RunProgress {
                last_sequence: 0,
                state: ProcedureRunState::Starting,
                supports_controls: false,
                callback_ids: HashSet::new(),
            },
        );

        assert!(bridge
            .handle_event(
                run_id.clone(),
                2,
                ipc::ProcedureEvent::Output {
                    stream: ipc::OutputStream::StandardOutput,
                    text: "too early".to_owned(),
                },
            )
            .is_err());
        let output = bridge
            .handle_event(
                run_id.clone(),
                1,
                ipc::ProcedureEvent::Output {
                    stream: ipc::OutputStream::StandardOutput,
                    text: "starting".to_owned(),
                },
            )
            .expect("first event should be accepted");
        assert!(matches!(
            output.kind,
            ProcedureEventKind::Output { ref text, .. } if text == "starting"
        ));

        let failed = bridge
            .handle_event(
                run_id,
                2,
                ipc::ProcedureEvent::Failed(BridgeError {
                    code: BridgeErrorCode::ExecutionFailed,
                    message: "known failure".to_owned(),
                    location: Some(WireSourceLocation {
                        path: "INST/procedures/checks.rb".to_owned(),
                        line: 12,
                        column: 3,
                    }),
                    ruby_backtrace: vec!["checks.rb:12".to_owned()],
                }),
            )
            .expect("failure event should preserve diagnostics");
        let ProcedureEventKind::Failed(diagnostic) = failed.kind else {
            panic!("expected failed event");
        };
        assert_eq!(diagnostic.message, "known failure");
        assert_eq!(
            diagnostic.location.expect("source location").path,
            PathBuf::from("INST/procedures/checks.rb")
        );
        assert_eq!(diagnostic.ruby_backtrace, vec!["checks.rb:12"]);
        assert!(diagnostic_from_error(
            BridgeError {
                code: BridgeErrorCode::ExecutionFailed,
                message: "invalid location".to_owned(),
                location: Some(WireSourceLocation {
                    path: "../outside.rb".to_owned(),
                    line: 1,
                    column: 1,
                }),
                ruby_backtrace: Vec::new(),
            },
            bridge.project_root.as_deref().expect("project root"),
        )
        .is_err());
        assert!(bridge
            .handle_event(failed.run_id, 3, ipc::ProcedureEvent::Completed,)
            .is_err());
        std::fs::remove_dir_all(project_root).expect("remove project fixture");
    }

    #[test]
    fn procedure_responses_must_match_their_correlated_run() {
        let run_id = ProcedureRunId::new("run-1");
        let mut bridge = ProcedureBridge::new(None);
        bridge
            .pending_requests
            .insert(RequestId(7), PendingRequest::Start(run_id.clone()));
        bridge.runs.insert(
            run_id.clone(),
            RunProgress {
                last_sequence: 0,
                state: ProcedureRunState::Starting,
                supports_controls: true,
                callback_ids: HashSet::new(),
            },
        );

        let response = bridge
            .handle_response(
                RequestId(7),
                ResponseOutcome::Accepted(HostResponse::ProcedureStarted {
                    run_id: "run-1".to_owned(),
                }),
            )
            .expect("matching start response should be accepted");
        assert_eq!(response, ProcedureResponse::Started { run_id });
        assert!(bridge
            .handle_response(
                RequestId(7),
                ResponseOutcome::Accepted(HostResponse::ShutdownAccepted),
            )
            .is_err());
    }

    #[test]
    fn limits_response_classes_require_an_explicit_allowed_library() {
        let (root, config, definition) = limits_response_fixture();
        let library_path = config.allowed_libraries[0].clone();
        let unlisted_path = config
            .project_root
            .join("targets")
            .join("INST")
            .join("lib")
            .join("unlisted.rb");
        std::fs::write(&unlisted_path, b"# unlisted").expect("unlisted library");
        let mut bridge = ProcedureBridge::new(Some(config));
        bridge
            .allow_limits_response(&definition.class_name, &library_path)
            .expect("configured limits-response library should be accepted");
        assert!(matches!(
            bridge.allow_limits_response("unlisted.rb", &unlisted_path),
            Err(BridgeProcessError::InvalidConfiguration(message))
                if message.contains("not in the bridge library allowlist")
        ));
        assert!(bridge
            .allow_limits_response(&definition.class_name, &library_path)
            .is_err());

        let context = ProcedureLimitsResponseContext {
            target: "INST".to_owned(),
            packet: "HEALTH_STATUS".to_owned(),
            item: "TEMP1".to_owned(),
            previous_state: ProcedureLimitState::Blue,
            current_state: ProcedureLimitState::YellowHigh,
            value: Some(ProcedureValue::Number(65.0)),
        };
        assert_eq!(
            bridge
                .invoke_limits_response(&definition, context.clone())
                .expect("non-red transitions are no-ops"),
            None
        );

        let mut denied_definition = definition.clone();
        denied_definition.class_name = "unlisted_response.rb".to_owned();
        assert!(matches!(
            bridge.invoke_limits_response(&denied_definition, context),
            Err(BridgeProcessError::ExtensionNotAllowlisted(class_name))
                if class_name == "unlisted_response.rb"
        ));
        std::fs::remove_dir_all(root).expect("remove limits-response fixture");
    }

    #[test]
    fn limits_response_request_round_trips_context_and_runtime_result() {
        let request = HostRequest::InvokeLimitsResponse {
            run_id: "limits-42".to_owned(),
            extension: LimitsResponseDescriptor {
                class_name: "example_limits_response.rb".to_owned(),
                library_path: "targets/INST/lib/example_limits_response.rb".to_owned(),
                arguments: vec!["custom setting".to_owned()],
                location: WireSourceLocation {
                    path: "targets/INST/cmd_tlm/inst_tlm.txt".to_owned(),
                    line: 11,
                    column: 5,
                },
            },
            context: LimitsResponseContext {
                target: "INST".to_owned(),
                packet: "HEALTH_STATUS".to_owned(),
                item: "TEMP1".to_owned(),
                previous_state: LimitState::YellowHigh,
                current_state: LimitState::RedHigh,
                value: Some(IpcValue::Number(86.0)),
            },
        };
        let response = HostResponse::LimitsResponseCompleted {
            run_id: "limits-42".to_owned(),
            class_name: "example_limits_response.rb".to_owned(),
            result: IpcValue::Null,
        };

        assert_eq!(
            serde_json::from_slice::<HostRequest>(
                &serde_json::to_vec(&request).expect("request serialization")
            )
            .expect("request deserialization"),
            request
        );
        assert_eq!(
            serde_json::from_slice::<HostResponse>(
                &serde_json::to_vec(&response).expect("response serialization")
            )
            .expect("response deserialization"),
            response
        );
    }

    #[test]
    fn limits_response_result_must_match_the_allowlisted_call() {
        let run_id = ProcedureRunId::new("limits-42");
        let class_name = "example_limits_response.rb".to_owned();
        let mut bridge = ProcedureBridge::new(None);
        bridge.runs.insert(
            run_id.clone(),
            RunProgress {
                last_sequence: 0,
                state: ProcedureRunState::Starting,
                supports_controls: false,
                callback_ids: HashSet::new(),
            },
        );
        bridge.pending_requests.insert(
            RequestId(42),
            PendingRequest::LimitsResponse {
                run_id: run_id.clone(),
                class_name: class_name.clone(),
            },
        );

        let response = bridge
            .handle_response(
                RequestId(42),
                ResponseOutcome::Accepted(HostResponse::LimitsResponseCompleted {
                    run_id: run_id.as_str().to_owned(),
                    class_name: class_name.clone(),
                    result: IpcValue::String("done".to_owned()),
                }),
            )
            .expect("matching extension result should be accepted");
        assert_eq!(
            response,
            ProcedureResponse::LimitsResponseCompleted {
                run_id: run_id.clone(),
                class_name,
                result: ProcedureValue::String("done".to_owned()),
            }
        );
        assert!(!bridge.runs.contains_key(&run_id));

        let next_run_id = ProcedureRunId::new("limits-43");
        bridge.runs.insert(
            next_run_id.clone(),
            RunProgress {
                last_sequence: 0,
                state: ProcedureRunState::Starting,
                supports_controls: false,
                callback_ids: HashSet::new(),
            },
        );
        bridge.pending_requests.insert(
            RequestId(43),
            PendingRequest::LimitsResponse {
                run_id: next_run_id.clone(),
                class_name: "example_limits_response.rb".to_owned(),
            },
        );
        assert!(bridge
            .handle_response(
                RequestId(43),
                ResponseOutcome::Accepted(HostResponse::LimitsResponseCompleted {
                    run_id: next_run_id.as_str().to_owned(),
                    class_name: "wrong.rb".to_owned(),
                    result: IpcValue::Null,
                }),
            )
            .is_err());
        assert!(!bridge.runs.contains_key(&next_run_id));
    }
}

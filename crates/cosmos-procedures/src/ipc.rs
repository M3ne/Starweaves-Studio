use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const IPC_PROTOCOL_VERSION: u16 = 2;
pub const MAX_FRAME_SIZE_BYTES: usize = 1_048_576;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "frame",
    content = "body",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum BridgeFrame {
    HostHello(HandshakeRequest),
    ServiceHello(HandshakeResponse),
    HandshakeRejected(HandshakeRejected),
    HostMessage(HostEnvelope),
    ServiceMessage(ServiceEnvelope),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandshakeRequest {
    pub session_id: String,
    pub supported_protocol_versions: Vec<u16>,
    pub host_version: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandshakeResponse {
    pub selected_protocol_version: u16,
    pub service_version: String,
    pub ruby_version: String,
    pub capabilities: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandshakeRejected {
    pub supported_protocol_versions: Vec<u16>,
    pub error: BridgeError,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostEnvelope {
    pub protocol_version: u16,
    pub message: HostMessage,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServiceEnvelope {
    pub protocol_version: u16,
    pub message: ServiceMessage,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    content = "body",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum HostMessage {
    Request {
        request_id: RequestId,
        request: HostRequest,
    },
    CallbackResponse {
        run_id: String,
        callback_id: CallbackId,
        outcome: CallbackOutcome,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    content = "body",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum ServiceMessage {
    Response {
        request_id: RequestId,
        outcome: ResponseOutcome,
    },
    CallbackRequest {
        run_id: String,
        callback_id: CallbackId,
        operation: CallbackOperation,
    },
    Event {
        run_id: String,
        sequence: u64,
        event: ProcedureEvent,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    content = "body",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum HostRequest {
    ConfigureSession {
        policy: SessionPolicy,
    },
    StartProcedure {
        run_id: String,
        procedure: ProcedureDescriptor,
        arguments: Vec<NamedValue>,
    },
    InvokeLimitsResponse {
        run_id: String,
        extension: LimitsResponseDescriptor,
        context: LimitsResponseContext,
    },
    ControlProcedure {
        run_id: String,
        control: ProcedureControl,
    },
    Shutdown,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    content = "body",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum ResponseOutcome {
    Accepted(HostResponse),
    Rejected(BridgeError),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    content = "body",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum HostResponse {
    SessionConfigured,
    ProcedureStarted {
        run_id: String,
    },
    LimitsResponseCompleted {
        run_id: String,
        class_name: String,
        result: IpcValue,
    },
    ControlAccepted {
        run_id: String,
        state: ProcedureRunState,
    },
    ShutdownAccepted,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionPolicy {
    pub project_root: String,
    pub allowed_libraries: Vec<String>,
    pub read_roots: Vec<String>,
    pub write_roots: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    content = "body",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum CallbackOutcome {
    Value(IpcValue),
    Acknowledged,
    Cancelled,
    Failed(BridgeError),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    content = "body",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum CallbackOperation {
    Ask {
        prompt: String,
        input_kind: InputKind,
    },
    MessageBox {
        title: Option<String>,
        message: String,
        choices: Vec<String>,
    },
    Prompt {
        message: String,
    },
    Command {
        target: String,
        command: String,
        parameters: Vec<NamedValue>,
        raw: bool,
        checks: CommandChecks,
    },
    Telemetry {
        target: String,
        packet: String,
        item: String,
        representation: TelemetryRepresentation,
    },
    WaitCheck {
        expression: String,
        timeout_ms: Option<u64>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    content = "body",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum ProcedureEvent {
    StateChanged(ProcedureRunState),
    Output { stream: OutputStream, text: String },
    Completed,
    Failed(BridgeError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProcedureRunState {
    Starting,
    Running,
    Paused,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProcedureControl {
    Continue,
    Pause,
    Resume,
    Stop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputStream {
    StandardOutput,
    StandardError,
    Log,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputKind {
    Any,
    Number,
    String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TelemetryRepresentation {
    Raw,
    Converted,
    Formatted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandChecks {
    pub range: bool,
    pub hazardous: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProcedureDescriptor {
    pub procedure_id: String,
    pub name: String,
    pub target: Option<String>,
    pub path: String,
    pub location: WireSourceLocation,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LimitsResponseDescriptor {
    pub class_name: String,
    pub library_path: String,
    pub arguments: Vec<String>,
    pub location: WireSourceLocation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LimitState {
    Blue,
    Green,
    YellowLow,
    YellowHigh,
    RedLow,
    RedHigh,
    Stale,
    Disabled,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LimitsResponseContext {
    pub target: String,
    pub packet: String,
    pub item: String,
    pub previous_state: LimitState,
    pub current_state: LimitState,
    pub value: Option<IpcValue>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireSourceLocation {
    pub path: String,
    pub line: u32,
    pub column: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NamedValue {
    pub name: String,
    pub value: IpcValue,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum IpcValue {
    Null,
    Boolean(bool),
    Integer(i64),
    Number(f64),
    NonFiniteNumber(NonFiniteNumber),
    String(String),
    Array(Vec<IpcValue>),
    Object(BTreeMap<String, IpcValue>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NonFiniteNumber {
    NotANumber,
    PositiveInfinity,
    NegativeInfinity,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RequestId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CallbackId(pub u64);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BridgeError {
    pub code: BridgeErrorCode,
    pub message: String,
    pub location: Option<WireSourceLocation>,
    pub ruby_backtrace: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BridgeErrorCode {
    ProtocolVersionMismatch,
    InvalidMessage,
    MessageTooLarge,
    InvalidRequest,
    ProcedureNotFound,
    UnsupportedOperation,
    CallbackRejected,
    PermissionDenied,
    ExecutionFailed,
    TimedOut,
    Cancelled,
    Internal,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handshake_frame_has_stable_tagged_shape_and_round_trips() {
        let frame = BridgeFrame::HostHello(HandshakeRequest {
            session_id: "session-1".to_owned(),
            supported_protocol_versions: vec![IPC_PROTOCOL_VERSION],
            host_version: "0.1.0".to_owned(),
        });

        let value = serde_json::to_value(&frame).expect("frame should serialize");
        assert_eq!(value["frame"], "host_hello");
        assert_eq!(
            value["body"]["supported_protocol_versions"][0],
            IPC_PROTOCOL_VERSION
        );
        assert_eq!(
            serde_json::from_value::<BridgeFrame>(value).expect("frame should deserialize"),
            frame
        );
    }

    #[test]
    fn host_controls_preserve_request_and_run_ids() {
        let frame = BridgeFrame::HostMessage(HostEnvelope {
            protocol_version: IPC_PROTOCOL_VERSION,
            message: HostMessage::Request {
                request_id: RequestId(7),
                request: HostRequest::ControlProcedure {
                    run_id: "run-1".to_owned(),
                    control: ProcedureControl::Stop,
                },
            },
        });

        let value = serde_json::to_value(&frame).expect("frame should serialize");
        assert_eq!(
            value["body"]["message"]["body"]["request_id"],
            serde_json::json!(7)
        );
        assert_eq!(
            value["body"]["message"]["body"]["request"]["type"],
            "control_procedure"
        );
        assert_eq!(
            serde_json::from_value::<BridgeFrame>(value).expect("frame should deserialize"),
            frame
        );
    }

    #[test]
    fn limits_response_invocation_preserves_allowlisted_extension_context() {
        let frame = BridgeFrame::HostMessage(HostEnvelope {
            protocol_version: IPC_PROTOCOL_VERSION,
            message: HostMessage::Request {
                request_id: RequestId(9),
                request: HostRequest::InvokeLimitsResponse {
                    run_id: "limits-1".to_owned(),
                    extension: LimitsResponseDescriptor {
                        class_name: "example_limits_response.rb".to_owned(),
                        library_path: "targets/INST/lib/example_limits_response.rb".to_owned(),
                        arguments: vec!["custom option".to_owned()],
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
                },
            },
        });

        let encoded = serde_json::to_value(&frame).expect("frame should serialize");
        assert_eq!(encoded["body"]["protocol_version"], IPC_PROTOCOL_VERSION);
        assert_eq!(
            encoded["body"]["message"]["body"]["request"]["type"],
            "invoke_limits_response"
        );
        assert_eq!(
            serde_json::from_value::<BridgeFrame>(encoded).expect("frame should deserialize"),
            frame
        );
    }

    #[test]
    fn service_events_keep_run_sequence_and_error_context() {
        let frame = BridgeFrame::ServiceMessage(ServiceEnvelope {
            protocol_version: IPC_PROTOCOL_VERSION,
            message: ServiceMessage::Event {
                run_id: "run-1".to_owned(),
                sequence: 4,
                event: ProcedureEvent::Failed(BridgeError {
                    code: BridgeErrorCode::ExecutionFailed,
                    message: "procedure failed".to_owned(),
                    location: Some(WireSourceLocation {
                        path: "procedures/checks.rb".to_owned(),
                        line: 12,
                        column: 3,
                    }),
                    ruby_backtrace: vec!["procedures/checks.rb:12".to_owned()],
                }),
            },
        });

        let encoded = serde_json::to_vec(&frame).expect("frame should serialize");
        assert!(encoded.len() < MAX_FRAME_SIZE_BYTES);
        assert_eq!(
            serde_json::from_slice::<BridgeFrame>(&encoded).expect("frame should deserialize"),
            frame
        );
    }

    #[test]
    fn non_finite_telemetry_numbers_have_explicit_wire_values() {
        let value = IpcValue::NonFiniteNumber(NonFiniteNumber::PositiveInfinity);

        let encoded = serde_json::to_value(&value).expect("value should serialize");
        assert_eq!(encoded["type"], "non_finite_number");
        assert_eq!(encoded["value"], "positive_infinity");
        assert_eq!(
            serde_json::from_value::<IpcValue>(encoded).expect("value should deserialize"),
            value
        );
    }

    #[test]
    fn malformed_struct_fields_are_rejected() {
        let value = serde_json::json!({
            "frame": "host_hello",
            "body": {
                "session_id": "session-1",
                "supported_protocol_versions": [IPC_PROTOCOL_VERSION],
                "host_version": "0.1.0",
                "unexpected": true
            }
        });

        assert!(serde_json::from_value::<BridgeFrame>(value).is_err());
    }

    #[test]
    fn malformed_event_variant_fields_are_rejected() {
        let value = serde_json::json!({
            "frame": "service_message",
            "body": {
                "protocol_version": IPC_PROTOCOL_VERSION,
                "message": {
                    "type": "event",
                    "body": {
                        "run_id": "run-1",
                        "sequence": 1,
                        "event": {
                            "type": "output",
                            "body": {
                                "stream": "log",
                                "text": "ready",
                                "unexpected": true
                            }
                        }
                    }
                }
            }
        });

        assert!(serde_json::from_value::<BridgeFrame>(value).is_err());
    }
}

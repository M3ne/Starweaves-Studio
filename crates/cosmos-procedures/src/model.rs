use std::{collections::BTreeMap, path::PathBuf};

use cosmos_config::SourceLocation;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcedureDefinition {
    pub id: ProcedureId,
    pub name: String,
    pub target: Option<String>,
    pub path: PathBuf,
    pub location: SourceLocation,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProcedureArgument {
    pub name: String,
    pub value: ProcedureValue,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcedureLimitsResponseDefinition {
    pub class_name: String,
    pub arguments: Vec<String>,
    pub location: SourceLocation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcedureLimitState {
    Blue,
    Green,
    YellowLow,
    YellowHigh,
    RedLow,
    RedHigh,
    Stale,
    Disabled,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProcedureLimitsResponseContext {
    pub target: String,
    pub packet: String,
    pub item: String,
    pub previous_state: ProcedureLimitState,
    pub current_state: ProcedureLimitState,
    pub value: Option<ProcedureValue>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ProcedureId(String);

impl ProcedureId {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ProcedureRunId(String);

impl ProcedureRunId {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ProcedureRequestId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CallbackId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcedureRunState {
    Starting,
    Running,
    Paused,
    Completed,
    Failed,
    Cancelled,
}

impl ProcedureRunState {
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcedureControl {
    Continue,
    Pause,
    Resume,
    Stop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcedureOutputStream {
    StandardOutput,
    StandardError,
    Log,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcedureDiagnosticCode {
    InvalidDefinition,
    UnsupportedOperation,
    CallbackRejected,
    PermissionDenied,
    BridgeUnavailable,
    ProtocolFailure,
    ExecutionFailure,
    TimedOut,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcedureDiagnostic {
    pub code: ProcedureDiagnosticCode,
    pub message: String,
    pub location: Option<SourceLocation>,
    pub ruby_backtrace: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ProcedureValue {
    Null,
    Boolean(bool),
    Integer(i64),
    Number(f64),
    String(String),
    Array(Vec<ProcedureValue>),
    Object(BTreeMap<String, ProcedureValue>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcedureInputKind {
    Any,
    Number,
    String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcedureTelemetryRepresentation {
    Raw,
    Converted,
    Formatted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProcedureCommandChecks {
    pub range: bool,
    pub hazardous: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProcedureCommand {
    pub target: String,
    pub command: String,
    pub parameters: BTreeMap<String, ProcedureValue>,
    pub raw: bool,
    pub checks: ProcedureCommandChecks,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcedureTelemetrySelector {
    pub target: String,
    pub packet: String,
    pub item: String,
    pub representation: ProcedureTelemetryRepresentation,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ProcedureCallback {
    Ask {
        prompt: String,
        input_kind: ProcedureInputKind,
    },
    MessageBox {
        title: Option<String>,
        message: String,
        choices: Vec<String>,
    },
    Prompt {
        message: String,
    },
    Command(ProcedureCommand),
    Telemetry(ProcedureTelemetrySelector),
    WaitCheck {
        expression: String,
        timeout_ms: Option<u64>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum ProcedureCallbackOutcome {
    Value(ProcedureValue),
    Acknowledged,
    Cancelled,
    Failed(ProcedureDiagnostic),
}

#[derive(Clone, Debug, PartialEq)]
pub enum ProcedureEventKind {
    StateChanged(ProcedureRunState),
    Output {
        stream: ProcedureOutputStream,
        text: String,
    },
    Completed,
    Failed(ProcedureDiagnostic),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProcedureEvent {
    pub run_id: ProcedureRunId,
    pub sequence: u64,
    pub kind: ProcedureEventKind,
}

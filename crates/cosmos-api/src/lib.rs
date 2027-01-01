//! Typed local APIs, JSON compatibility APIs, and events.

use std::collections::HashMap;
use std::path::Path;

use cosmos_codec::{
    decode_telemetry_from_project, evaluate_limits, DecodeTelemetryRequest, DecodedPacket,
    ItemRuntimeState, LimitsState, PacketValue,
};
use cosmos_config::{Diagnostic, DiagnosticSeverity, SourceLocation};
use cosmos_model::{DataType, ItemDefinition, PacketDefinition, PacketKind, ProjectModel};
use cosmos_server::{ServerCommand, ServerCoordinator, ServerEvent};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApiErrorKind {
    UnknownTarget,
    UnknownPacket,
    UnknownItem,
    InvalidParameters,
    InvalidRuntime,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ApiError {
    pub kind: ApiErrorKind,
    pub message: String,
    pub location: Option<SourceLocation>,
}

impl ApiError {
    fn new(kind: ApiErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            location: None,
        }
    }

    fn at(mut self, location: SourceLocation) -> Self {
        self.location = Some(location);
        self
    }

    fn with_location(mut self, location: Option<SourceLocation>) -> Self {
        self.location = location;
        self
    }

    pub fn diagnostic(&self) -> Diagnostic {
        Diagnostic {
            severity: DiagnosticSeverity::Error,
            message: self.message.clone(),
            location: self.location.clone().unwrap_or_else(|| SourceLocation {
                path: "cosmos-api".into(),
                line: 1,
                column: 1,
            }),
        }
    }
}

pub type ApiResult<T> = Result<T, ApiError>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PacketSummary {
    pub name: String,
    pub description: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CommandParameter {
    pub name: String,
    pub default: Option<Value>,
    pub states: Option<HashMap<String, Value>>,
    pub description: Option<String>,
    pub units_name: Option<String>,
    pub units_abbreviation: Option<String>,
    pub required: bool,
    pub data_type: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TelemetryItem {
    pub name: String,
    pub states: Option<HashMap<String, Value>>,
    pub description: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TelemetryPacketRow {
    pub name: String,
    pub value: Option<Value>,
    pub limits_state: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct JsonResponse {
    pub name: String,
    pub value: Value,
}

pub struct CosmosApi {
    project: ProjectModel,
    server: Option<ServerCoordinator>,
}

impl CosmosApi {
    pub fn load_project(root: impl AsRef<Path>) -> ApiResult<Self> {
        let loaded = cosmos_model::load_project_model(root);
        if let Some(project) = loaded.project {
            Ok(Self {
                project,
                server: None,
            })
        } else {
            let diagnostic = loaded
                .diagnostics
                .into_iter()
                .find(|diagnostic| diagnostic.severity == DiagnosticSeverity::Error);
            Err(if let Some(diagnostic) = diagnostic {
                ApiError::new(ApiErrorKind::InvalidRuntime, diagnostic.message)
                    .at(diagnostic.location)
            } else {
                ApiError::new(
                    ApiErrorKind::InvalidRuntime,
                    "project model could not be loaded",
                )
            })
        }
    }

    pub fn project(&self) -> &ProjectModel {
        &self.project
    }

    pub fn attach_server(&mut self, server: ServerCoordinator) {
        self.server = Some(server);
    }

    pub fn server_mut(&mut self) -> Option<&mut ServerCoordinator> {
        self.server.as_mut()
    }

    pub fn server(&self) -> Option<&ServerCoordinator> {
        self.server.as_ref()
    }

    pub fn next_event(&mut self) -> Option<ServerEvent> {
        self.server.as_mut().and_then(|server| server.next_event())
    }

    pub fn handle_server_command(&mut self, command: ServerCommand) -> ApiResult<Vec<ServerEvent>> {
        let server = self
            .server
            .as_mut()
            .ok_or_else(|| ApiError::new(ApiErrorKind::InvalidRuntime, "server is not attached"))?;
        server.handle_command(command).map_err(|error| {
            ApiError::new(ApiErrorKind::InvalidRuntime, error.message).with_location(error.location)
        })
    }

    pub fn get_server_state(&self) -> ApiResult<&'static str> {
        let server = self
            .server
            .as_ref()
            .ok_or_else(|| ApiError::new(ApiErrorKind::InvalidRuntime, "server is not attached"))?;
        Ok(match server.state {
            cosmos_server::ServerState::Configured => "CONFIGURED",
            cosmos_server::ServerState::Starting => "STARTING",
            cosmos_server::ServerState::Running => "RUNNING",
            cosmos_server::ServerState::Stopping => "STOPPING",
            cosmos_server::ServerState::Stopped => "STOPPED",
            cosmos_server::ServerState::Restarting => "RESTARTING",
            cosmos_server::ServerState::Failed => "FAILED",
        })
    }

    pub fn get_target_list(&self) -> Vec<String> {
        let mut targets: Vec<String> = self.project.targets.keys().cloned().collect();
        targets.sort_by_key(|target| target.to_ascii_lowercase());
        targets
    }

    fn require_target(&self, target: &str) -> ApiResult<&cosmos_model::TargetModel> {
        self.project
            .targets
            .get(target)
            .or_else(|| {
                self.project
                    .targets
                    .iter()
                    .find_map(|(name, model)| name.eq_ignore_ascii_case(target).then_some(model))
            })
            .ok_or_else(|| {
                ApiError::new(
                    ApiErrorKind::UnknownTarget,
                    format!("unknown target '{target}'"),
                )
            })
    }

    fn find_packet(
        &self,
        target: &str,
        packet: &str,
        kind: PacketKind,
    ) -> ApiResult<&PacketDefinition> {
        self.project
            .packets
            .iter()
            .find(|candidate| {
                candidate.kind == kind
                    && candidate.target.eq_ignore_ascii_case(target)
                    && candidate.name.eq_ignore_ascii_case(packet)
            })
            .ok_or_else(|| {
                ApiError::new(
                    ApiErrorKind::UnknownPacket,
                    format!(
                        "unknown {kind_name} packet '{target} {packet}'",
                        kind_name = packet_kind_name(kind)
                    ),
                )
                .at(SourceLocation {
                    path: self.project.config.system.path.clone(),
                    line: 1,
                    column: 1,
                })
            })
    }

    pub fn get_cmd_list(&self, target: &str) -> ApiResult<Vec<PacketSummary>> {
        self.require_target(target)?;
        let mut packets: Vec<PacketSummary> = self
            .project
            .packets
            .iter()
            .filter(|packet| {
                packet.kind == PacketKind::Command && packet.target.eq_ignore_ascii_case(target)
            })
            .map(|packet| PacketSummary {
                name: packet.name.clone(),
                description: packet.description.clone(),
            })
            .collect();
        packets.sort_by(|left, right| {
            left.name
                .to_ascii_lowercase()
                .cmp(&right.name.to_ascii_lowercase())
        });
        Ok(packets)
    }

    pub fn get_tlm_list(&self, target: &str) -> ApiResult<Vec<PacketSummary>> {
        self.require_target(target)?;
        let mut packets: Vec<PacketSummary> = self
            .project
            .packets
            .iter()
            .filter(|packet| {
                packet.kind == PacketKind::Telemetry && packet.target.eq_ignore_ascii_case(target)
            })
            .map(|packet| PacketSummary {
                name: packet.name.clone(),
                description: packet.description.clone(),
            })
            .collect();
        packets.sort_by(|left, right| {
            left.name
                .to_ascii_lowercase()
                .cmp(&right.name.to_ascii_lowercase())
        });
        Ok(packets)
    }

    pub fn get_cmd_param_list(
        &self,
        target: &str,
        packet: &str,
    ) -> ApiResult<Vec<CommandParameter>> {
        let packet = self.find_packet(target, packet, PacketKind::Command)?;
        Ok(packet
            .items
            .iter()
            .filter(|item| {
                matches!(
                    item.kind,
                    cosmos_model::ItemKind::Parameter | cosmos_model::ItemKind::ArrayParameter
                )
            })
            .map(command_parameter)
            .collect())
    }

    pub fn get_tlm_item_list(&self, target: &str, packet: &str) -> ApiResult<Vec<TelemetryItem>> {
        let packet = self.find_packet(target, packet, PacketKind::Telemetry)?;
        let mut items: Vec<TelemetryItem> = packet.items.iter().map(telemetry_item).collect();
        items.sort_by_key(|item| telemetry_item_order(&item.name));
        Ok(items)
    }

    pub fn get_tlm_packet(
        &self,
        target: &str,
        packet: &str,
        buffer: &[u8],
    ) -> ApiResult<Vec<TelemetryPacketRow>> {
        let operation = decode_telemetry_from_project(
            &self.project,
            target,
            packet,
            buffer,
            &DecodeTelemetryRequest {
                packet_time_seconds: None,
                receive_time_seconds: None,
                received_count: 0,
                packet_count: 0,
            },
        );
        let decoded = operation.value.ok_or_else(|| {
            let diagnostic = operation.diagnostics.into_iter().next();
            if let Some(diagnostic) = diagnostic {
                ApiError::new(ApiErrorKind::InvalidRuntime, diagnostic.message)
                    .at(diagnostic.location)
            } else {
                ApiError::new(ApiErrorKind::InvalidRuntime, "telemetry decode failed")
            }
        })?;
        let packet_definition = self.find_packet(target, packet, PacketKind::Telemetry)?;
        telemetry_packet_rows(packet_definition, &decoded)
    }

    pub fn execute_json(&mut self, method: &str, args: &[Value]) -> ApiResult<JsonResponse> {
        let value = match method {
            "get_target_list" => json!(self.get_target_list()),
            "get_cmd_list" => {
                let packets = self.get_cmd_list(json_string(args, 0, "target")?)?;
                json!(packets
                    .iter()
                    .map(|packet| { json!([packet.name, packet.description]) })
                    .collect::<Vec<_>>())
            }
            "get_tlm_list" => {
                let packets = self.get_tlm_list(json_string(args, 0, "target")?)?;
                json!(packets
                    .iter()
                    .map(|packet| { json!([packet.name, packet.description]) })
                    .collect::<Vec<_>>())
            }
            "get_cmd_param_list" => {
                let parameters = self.get_cmd_param_list(
                    json_string(args, 0, "target")?,
                    json_string(args, 1, "packet")?,
                )?;
                json!(parameters
                    .iter()
                    .map(command_parameter_json)
                    .collect::<Vec<_>>())
            }
            "get_tlm_item_list" => {
                let items = self.get_tlm_item_list(
                    json_string(args, 0, "target")?,
                    json_string(args, 1, "packet")?,
                )?;
                json!(items
                    .iter()
                    .map(|item| { json!([item.name, item.states, item.description]) })
                    .collect::<Vec<_>>())
            }
            "get_tlm_packet" => {
                let target = json_string(args, 0, "target")?;
                let packet = json_string(args, 1, "packet")?;
                let buffer = json_hex_bytes(args, 2, "packet_buffer")?;
                let rows = self.get_tlm_packet(target, packet, &buffer)?;
                json!(rows
                    .iter()
                    .map(|row| { json!([row.name, row.value, row.limits_state]) })
                    .collect::<Vec<_>>())
            }
            "start_server" => {
                let events = self.handle_server_command(ServerCommand::Start)?;
                json!(events.len())
            }
            "stop_server" => {
                let events = self.handle_server_command(ServerCommand::Stop)?;
                json!(events.len())
            }
            "restart_server" => {
                let events = self.handle_server_command(ServerCommand::Restart)?;
                json!(events.len())
            }
            "get_server_state" => json!(self.get_server_state()?),
            _ => {
                return Err(ApiError::new(
                    ApiErrorKind::InvalidParameters,
                    format!("unknown JSON API method '{method}'"),
                ));
            }
        };
        Ok(JsonResponse {
            name: method.to_string(),
            value,
        })
    }
}

fn packet_kind_name(kind: PacketKind) -> &'static str {
    match kind {
        PacketKind::Command => "command",
        PacketKind::Telemetry => "telemetry",
    }
}

fn json_string<'a>(args: &'a [Value], index: usize, name: &str) -> ApiResult<&'a str> {
    args.get(index).and_then(Value::as_str).ok_or_else(|| {
        ApiError::new(
            ApiErrorKind::InvalidParameters,
            format!("JSON API argument '{name}' must be a string"),
        )
    })
}

fn json_hex_bytes(args: &[Value], index: usize, name: &str) -> ApiResult<Vec<u8>> {
    let text = json_string(args, index, name)?;
    if text.len() % 2 != 0 {
        return Err(ApiError::new(
            ApiErrorKind::InvalidParameters,
            format!("JSON API argument '{name}' must contain an even-length hex string"),
        ));
    }
    let mut bytes = Vec::with_capacity(text.len() / 2);
    let chars: Vec<char> = text.chars().collect();
    for pair in chars.chunks(2) {
        let pair: String = pair.iter().collect();
        let byte = u8::from_str_radix(&pair, 16).map_err(|_| {
            ApiError::new(
                ApiErrorKind::InvalidParameters,
                format!("JSON API argument '{name}' contains invalid hexadecimal"),
            )
        })?;
        bytes.push(byte);
    }
    Ok(bytes)
}

fn parse_default(item: &ItemDefinition) -> Option<Value> {
    let text = item.constraints.default_value.as_deref()?;
    match item.data_type {
        DataType::Uint => text
            .parse::<u128>()
            .ok()
            .map(|value| json!(value))
            .or_else(|| {
                text.starts_with("0x")
                    .then(|| Value::String(text.to_string()))
            }),
        DataType::Int => text.parse::<i128>().ok().map(|value| json!(value)),
        DataType::Float => text.parse::<f64>().ok().map(|value| json!(value)),
        DataType::String | DataType::Block => Some(Value::String(text.to_string())),
        DataType::Derived => None,
    }
}

fn command_parameter(item: &ItemDefinition) -> CommandParameter {
    let states = if item.states.is_empty() {
        None
    } else {
        let mut states = HashMap::new();
        for state in &item.states {
            states.insert(state.name.clone(), state_value(&state.value));
        }
        Some(states)
    };
    CommandParameter {
        name: item.name.clone(),
        default: parse_default(item),
        states,
        description: item.description.clone(),
        units_name: item.units.as_ref().map(|units| units.name.clone()),
        units_abbreviation: item.units.as_ref().map(|units| units.abbreviation.clone()),
        required: item.required,
        data_type: data_type_name(item.data_type).to_string(),
    }
}

fn command_parameter_json(parameter: &CommandParameter) -> Value {
    json!([
        parameter.name,
        parameter.default,
        parameter.states,
        parameter.description,
        parameter.units_name,
        parameter.units_abbreviation,
        parameter.required,
        parameter.data_type
    ])
}

fn telemetry_item(item: &ItemDefinition) -> TelemetryItem {
    let states = if item.states.is_empty() {
        None
    } else {
        let mut states = HashMap::new();
        for state in &item.states {
            states.insert(state.name.clone(), state_value(&state.value));
        }
        Some(states)
    };
    TelemetryItem {
        name: item.name.clone(),
        states,
        description: item.description.clone(),
    }
}

fn telemetry_item_order(name: &str) -> (usize, usize) {
    const PACKET_ORDER: [&str; 5] = [
        "PACKET_TIMESECONDS",
        "PACKET_TIMEFORMATTED",
        "RECEIVED_TIMESECONDS",
        "RECEIVED_TIMEFORMATTED",
        "RECEIVED_COUNT",
    ];
    const DERIVED_ORDER: [&str; 8] = [
        "TIMESECONDS",
        "TIMEFORMATTED",
        "TEMP1HIGH",
        "TEMP1LOW",
        "TEMP1MAX",
        "TEMP1MIN",
        "TEMP1MEAN",
        "TEMP1STDDEV",
    ];
    if let Some(index) = PACKET_ORDER.iter().position(|candidate| candidate == &name) {
        (0, index)
    } else if let Some(index) = DERIVED_ORDER
        .iter()
        .position(|candidate| candidate == &name)
    {
        (1, index)
    } else {
        (2, 0)
    }
}

fn state_value(value: &str) -> Value {
    if let Ok(integer) = value.parse::<i128>() {
        json!(integer)
    } else if let Ok(float) = value.parse::<f64>() {
        json!(float)
    } else {
        Value::String(value.to_string())
    }
}

fn data_type_name(data_type: DataType) -> &'static str {
    match data_type {
        DataType::Uint => "UINT",
        DataType::Int => "INT",
        DataType::Float => "FLOAT",
        DataType::String => "STRING",
        DataType::Block => "BLOCK",
        DataType::Derived => "DERIVED",
    }
}

fn packet_value_to_json(value: &PacketValue) -> Value {
    match value {
        PacketValue::Integer(value) => json!(value),
        PacketValue::Unsigned(value) => json!(value),
        PacketValue::Float(value) => json!(value),
        PacketValue::String(bytes) => Value::String(
            String::from_utf8(bytes.clone())
                .unwrap_or_else(|_| bytes.iter().map(|byte| *byte as char).collect()),
        ),
        PacketValue::Array(values) => {
            Value::Array(values.iter().map(packet_value_to_json).collect())
        }
    }
}

fn telemetry_packet_rows(
    packet: &PacketDefinition,
    decoded: &DecodedPacket,
) -> ApiResult<Vec<TelemetryPacketRow>> {
    let mut rows = Vec::new();
    for item in &packet.items {
        let name = item.name.to_ascii_uppercase();
        let value = decoded
            .values
            .converted
            .get(&name)
            .or_else(|| decoded.values.raw.get(&name));
        let mut runtime = ItemRuntimeState::default();
        let limits_state = if let (Some(converted), false) = (value, item.limits.is_empty()) {
            let numeric = match converted {
                PacketValue::Integer(value) => Some(*value as f64),
                PacketValue::Unsigned(value) => Some(*value as f64),
                PacketValue::Float(value) => Some(*value),
                PacketValue::String(_) | PacketValue::Array(_) => None,
            };
            if let Some(numeric) = numeric {
                evaluate_limits(item, numeric, None, &mut runtime).ok()
            } else {
                None
            }
            .map(limits_state_name)
        } else {
            None
        };
        rows.push(TelemetryPacketRow {
            name: item.name.clone(),
            value: value.map(packet_value_to_json),
            limits_state,
        });
    }
    Ok(rows)
}

fn limits_state_name(state: LimitsState) -> String {
    match state {
        LimitsState::Blue => "BLUE",
        LimitsState::Green => "GREEN",
        LimitsState::YellowLow => "YELLOW_LOW",
        LimitsState::YellowHigh => "YELLOW_HIGH",
        LimitsState::RedLow => "RED_LOW",
        LimitsState::RedHigh => "RED_HIGH",
        LimitsState::Stale => "STALE",
        LimitsState::Disabled => "DISABLED",
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use cosmos_replay::PacketLogReader;

    fn fixture_root() -> std::path::PathBuf {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("corpus/fixtures/cosmos-4.5.2/demo")
    }

    fn log_path() -> std::path::PathBuf {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("corpus/golden/packet_logs/phase0.bin")
    }

    #[test]
    fn typed_api_lists_demo_targets_commands_and_telemetry() {
        let api = CosmosApi::load_project(fixture_root()).unwrap();
        assert!(api.get_target_list().contains(&"INST".to_string()));

        let commands = api.get_cmd_list("INST").unwrap();
        assert!(commands.iter().any(|packet| packet.name == "COLLECT"));

        let telemetry = api.get_tlm_list("INST").unwrap();
        assert!(telemetry
            .iter()
            .any(|packet| packet.name == "HEALTH_STATUS"));
    }

    #[test]
    fn typed_api_returns_command_parameters_and_telemetry_items() {
        let api = CosmosApi::load_project(fixture_root()).unwrap();

        let parameters = api.get_cmd_param_list("INST", "COLLECT").unwrap();
        assert!(parameters.iter().any(|parameter| parameter.name == "TYPE"));
        assert!(parameters
            .iter()
            .any(|parameter| parameter.data_type == "FLOAT"));

        let items = api.get_tlm_item_list("INST", "HEALTH_STATUS").unwrap();
        assert!(items.iter().any(|item| item.name == "TEMP1"));
        assert!(items.iter().any(|item| item.name == "PACKET_TIMESECONDS"));
    }

    #[test]
    fn typed_api_decodes_golden_health_status_packet() {
        let api = CosmosApi::load_project(fixture_root()).unwrap();
        let summary = PacketLogReader::read_all(&log_path()).unwrap();
        let record = summary
            .records
            .iter()
            .find(|record| record.target == "INST" && record.packet == "HEALTH_STATUS")
            .unwrap();

        let rows = api
            .get_tlm_packet("INST", "HEALTH_STATUS", &record.buffer)
            .unwrap();
        assert!(rows.iter().any(|row| row.name == "TEMP1"));
        assert!(rows.iter().any(|row| row.name == "CCSDSVER"));
    }

    #[test]
    fn json_api_preserves_names_and_rejects_invalid_requests() {
        let mut api = CosmosApi::load_project(fixture_root()).unwrap();

        let targets = api.execute_json("get_target_list", &[]).unwrap();
        assert_eq!(targets.name, "get_target_list");
        assert!(targets
            .value
            .as_array()
            .unwrap()
            .iter()
            .any(|value| value == "INST"));

        let commands = api.execute_json("get_cmd_list", &[json!("INST")]).unwrap();
        assert_eq!(commands.name, "get_cmd_list");
        assert!(!commands.value.as_array().unwrap().is_empty());

        assert!(api.execute_json("get_cmd_list", &[]).is_err());
        assert!(api.execute_json("unknown_method", &[]).is_err());
        assert!(api
            .execute_json(
                "get_tlm_packet",
                &[json!("INST"), json!("HEALTH_STATUS"), json!("not-hex")],
            )
            .is_err());

        assert!(api.execute_json("get_server_state", &[]).is_err());
        let project = api.project().clone();
        let coordinator = ServerCoordinator::new(Some(project), 4).unwrap();
        api.attach_server(coordinator);
        assert_eq!(
            api.execute_json("get_server_state", &[]).unwrap().value,
            json!("CONFIGURED")
        );
        assert!(api.execute_json("start_server", &[]).is_ok());
        assert_eq!(
            api.execute_json("get_server_state", &[]).unwrap().value,
            json!("RUNNING")
        );
        assert!(api.execute_json("stop_server", &[]).is_ok());
    }

    #[test]
    fn typed_api_rejects_unknown_targets_packets_and_items() {
        let api = CosmosApi::load_project(fixture_root()).unwrap();
        assert_eq!(
            api.get_tlm_list("NO_SUCH_TARGET").unwrap_err().kind,
            ApiErrorKind::UnknownTarget
        );
        assert_eq!(
            api.get_tlm_item_list("INST", "NO_SUCH_PACKET")
                .unwrap_err()
                .kind,
            ApiErrorKind::UnknownPacket
        );
        assert!(api
            .get_tlm_packet("INST", "HEALTH_STATUS", &[0u8; 8])
            .is_err());
    }

    #[test]
    fn api_error_produces_a_source_location_diagnostic() {
        let error =
            ApiError::new(ApiErrorKind::InvalidParameters, "invalid request").at(SourceLocation {
                path: "api-test.txt".into(),
                line: 4,
                column: 2,
            });
        let diagnostic = error.diagnostic();
        assert_eq!(diagnostic.location.line, 4);
        assert_eq!(diagnostic.location.column, 2);
    }
}

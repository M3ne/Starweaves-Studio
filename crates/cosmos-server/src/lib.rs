//! Command and telemetry server orchestration.

use std::collections::{HashMap, VecDeque};

pub use cosmos_codec::{
    DecodedPacket, EncodedPacket, ItemRuntimeState, LimitsState, PacketIdentity,
    PacketRuntimeState, PacketValue,
};
pub use cosmos_model::ProjectModel;
pub use cosmos_transport::{
    ConnectionState, InterfaceConfig, InterfaceLifecycle, InterfaceStatus, Transport,
    TransportError, TransportErrorKind,
};

use cosmos_codec::{
    decode_telemetry_from_project, encode_command_from_project, evaluate_limits, mark_packet_stale,
    update_packet_runtime, update_processor, DecodeTelemetryRequest,
};
use cosmos_config::{Diagnostic, DiagnosticSeverity, SourceLocation};
use cosmos_replay::{PacketLogType, PacketReplay};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerState {
    Configured,
    Starting,
    Running,
    Stopping,
    Stopped,
    Restarting,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerCommand {
    Start,
    Stop,
    Restart,
    Cancel,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ServerEvent {
    StateChanged(ServerState),
    InterfaceStateChanged(String, ConnectionState),
    InterfaceError(String, TransportError),
    CommandSent(PacketIdentity, Vec<u8>),
    TelemetryReceived(DecodedPacket),
    LimitsChanged(PacketIdentity, PacketRuntimeState),
    LimitsTransition(LimitsTransition),
    Diagnostic(Diagnostic),
}

#[derive(Clone, Debug, PartialEq)]
pub struct LimitsTransition {
    pub packet: PacketIdentity,
    pub item: String,
    pub previous: LimitsState,
    pub current: LimitsState,
    pub value: Option<PacketValue>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerError {
    pub kind: TransportErrorKind,
    pub message: String,
    pub location: Option<SourceLocation>,
}

impl ServerError {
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

    pub fn diagnostic(&self) -> Diagnostic {
        Diagnostic {
            severity: DiagnosticSeverity::Error,
            message: self.message.clone(),
            location: self.location.clone().unwrap_or_else(|| SourceLocation {
                path: "server".into(),
                line: 1,
                column: 1,
            }),
        }
    }
}

pub struct BoundedServerQueue<T> {
    entries: VecDeque<T>,
    capacity: usize,
}

impl<T> BoundedServerQueue<T> {
    pub fn new(capacity: usize) -> Result<Self, ServerError> {
        if capacity == 0 {
            return Err(ServerError::new(
                TransportErrorKind::InvalidConfiguration,
                "bounded server queue capacity must be greater than zero",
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

    pub fn push(&mut self, value: T) -> Result<(), ServerError> {
        if self.is_full() {
            return Err(ServerError::new(
                TransportErrorKind::InvalidConfiguration,
                "bounded server queue is full",
            ));
        }
        self.entries.push_back(value);
        Ok(())
    }

    pub fn pop(&mut self) -> Option<T> {
        self.entries.pop_front()
    }
}

pub struct ServerInterface {
    pub lifecycle: InterfaceLifecycle,
    pub transport: Box<dyn Transport>,
}

impl ServerInterface {
    pub fn new(
        config: InterfaceConfig,
        transport: Box<dyn Transport>,
    ) -> Result<Self, ServerError> {
        let lifecycle = InterfaceLifecycle::new(config).map_err(|error| ServerError {
            kind: error.kind,
            message: error.message,
            location: error.location,
        })?;
        Ok(Self {
            lifecycle,
            transport,
        })
    }

    pub fn status(&self) -> &InterfaceStatus {
        self.lifecycle.status()
    }

    pub fn handle_command(
        &mut self,
        command: cosmos_transport::InterfaceCommand,
    ) -> Result<Vec<cosmos_transport::InterfaceEvent>, ServerError> {
        self.lifecycle
            .handle_command(command, self.transport.as_mut())
            .map_err(|error| ServerError {
                kind: error.kind,
                message: error.message,
                location: error.location,
            })
    }

    pub fn poll_send(&mut self) -> Result<Vec<cosmos_transport::InterfaceEvent>, ServerError> {
        self.lifecycle
            .poll_send(self.transport.as_mut())
            .map_err(|error| ServerError {
                kind: error.kind,
                message: error.message,
                location: error.location,
            })
    }

    pub fn poll_receive(
        &mut self,
        buffer_size: usize,
    ) -> Result<Vec<cosmos_transport::InterfaceEvent>, ServerError> {
        self.lifecycle
            .poll_receive(self.transport.as_mut(), buffer_size)
            .map_err(|error| ServerError {
                kind: error.kind,
                message: error.message,
                location: error.location,
            })
    }

    pub fn graceful_shutdown(&mut self) -> Result<(), ServerError> {
        self.lifecycle
            .graceful_shutdown(self.transport.as_mut())
            .map_err(|error| ServerError {
                kind: error.kind,
                message: error.message,
                location: error.location,
            })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerRouter {
    pub name: String,
    pub routes: Vec<String>,
    pub enabled: bool,
    pub duplicate_delivery: bool,
}

impl ServerRouter {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            routes: Vec::new(),
            enabled: true,
            duplicate_delivery: false,
        }
    }

    pub fn add_route(&mut self, target: impl Into<String>) {
        let target = target.into();
        if !self
            .routes
            .iter()
            .any(|route| route.eq_ignore_ascii_case(&target))
        {
            self.routes.push(target);
        }
    }

    pub fn remove_route(&mut self, target: &str) {
        self.routes
            .retain(|route| !route.eq_ignore_ascii_case(target));
    }

    pub fn route_packet(&self, target: &str) -> bool {
        self.enabled
            && (target.eq_ignore_ascii_case(&self.name)
                || self
                    .routes
                    .iter()
                    .any(|route| route.eq_ignore_ascii_case(target)))
    }

    pub fn route_count(&self, target: &str) -> usize {
        if !self.enabled {
            return 0;
        }
        let matching_routes = self
            .routes
            .iter()
            .filter(|route| route.eq_ignore_ascii_case(target))
            .count();
        if matching_routes == 0 {
            0
        } else if self.duplicate_delivery {
            matching_routes
        } else {
            1
        }
    }
}

pub struct ServerCoordinator {
    pub state: ServerState,
    pub project: Option<ProjectModel>,
    pub interfaces: HashMap<String, ServerInterface>,
    pub routers: HashMap<String, ServerRouter>,
    pub interface_routes: HashMap<String, Vec<String>>,
    pub packet_runtime: HashMap<PacketIdentity, PacketRuntimeState>,
    pub packet_counters: HashMap<PacketIdentity, u64>,
    pub item_counters: HashMap<(PacketIdentity, String), u64>,
    pub event_queue: BoundedServerQueue<ServerEvent>,
    pub diagnostics: Vec<Diagnostic>,
}

impl ServerCoordinator {
    pub fn new(project: Option<ProjectModel>, event_capacity: usize) -> Result<Self, ServerError> {
        Ok(Self {
            state: ServerState::Configured,
            project,
            interfaces: HashMap::new(),
            routers: HashMap::new(),
            interface_routes: HashMap::new(),
            packet_runtime: HashMap::new(),
            packet_counters: HashMap::new(),
            item_counters: HashMap::new(),
            event_queue: BoundedServerQueue::new(event_capacity)?,
            diagnostics: Vec::new(),
        })
    }

    pub fn add_interface(
        &mut self,
        name: impl Into<String>,
        config: InterfaceConfig,
        transport: Box<dyn Transport>,
    ) -> Result<(), ServerError> {
        let name = name.into();
        let interface = ServerInterface::new(config, transport)?;
        self.interfaces.insert(name, interface);
        Ok(())
    }

    pub fn remove_interface(&mut self, name: &str) -> Result<(), ServerError> {
        let mut interface = self.interfaces.remove(name).ok_or_else(|| {
            ServerError::new(
                TransportErrorKind::Disconnected,
                format!("unknown interface '{name}'"),
            )
        })?;
        interface.graceful_shutdown()?;
        Ok(())
    }

    pub fn add_router(&mut self, router: ServerRouter) {
        self.routers.insert(router.name.clone(), router);
    }

    pub fn set_router_enabled(&mut self, name: &str, enabled: bool) -> Result<(), ServerError> {
        let router = self.routers.get_mut(name).ok_or_else(|| {
            ServerError::new(
                TransportErrorKind::Disconnected,
                format!("unknown router '{name}'"),
            )
        })?;
        router.enabled = enabled;
        Ok(())
    }

    fn publish_event(&mut self, event: ServerEvent) -> Result<(), ServerError> {
        if let Err(error) = self.event_queue.push(event.clone()) {
            let diagnostic = Diagnostic {
                severity: DiagnosticSeverity::Warning,
                message: "bounded server event queue is full; backpressure applied".to_string(),
                location: ServerCoordinator::server_location(),
            };
            self.diagnostics.push(diagnostic);
            return Err(error);
        }
        Ok(())
    }

    pub fn route_interface(&mut self, interface: impl Into<String>, target: impl Into<String>) {
        let interface = interface.into();
        let target = target.into();
        let routes = self.interface_routes.entry(interface).or_default();
        if !routes
            .iter()
            .any(|route| route.eq_ignore_ascii_case(&target))
        {
            routes.push(target);
        }
    }

    pub fn handle_command(
        &mut self,
        command: ServerCommand,
    ) -> Result<Vec<ServerEvent>, ServerError> {
        let mut events = Vec::new();
        match command {
            ServerCommand::Start => {
                self.state = ServerState::Starting;
                events.push(ServerEvent::StateChanged(ServerState::Starting));
                for (name, interface) in &mut self.interfaces {
                    let interface_events = interface
                        .handle_command(cosmos_transport::InterfaceCommand::Start)
                        .map_err(|error| {
                            self.state = ServerState::Failed;
                            error
                        })?;
                    for event in interface_events {
                        events.extend(ServerCoordinator::map_interface_event(name, event));
                    }
                }
                self.state = ServerState::Running;
                events.push(ServerEvent::StateChanged(ServerState::Running));
            }
            ServerCommand::Stop => {
                self.state = ServerState::Stopping;
                events.push(ServerEvent::StateChanged(ServerState::Stopping));
                for (name, interface) in &mut self.interfaces {
                    let interface_events =
                        interface.handle_command(cosmos_transport::InterfaceCommand::Stop)?;
                    for event in interface_events {
                        events.extend(ServerCoordinator::map_interface_event(name, event));
                    }
                }
                self.state = ServerState::Stopped;
                events.push(ServerEvent::StateChanged(ServerState::Stopped));
            }
            ServerCommand::Restart => {
                self.state = ServerState::Restarting;
                events.push(ServerEvent::StateChanged(ServerState::Restarting));
                for (name, interface) in &mut self.interfaces {
                    let stop_events =
                        interface.handle_command(cosmos_transport::InterfaceCommand::Stop)?;
                    for event in stop_events {
                        events.extend(ServerCoordinator::map_interface_event(name, event));
                    }
                    let start_events =
                        interface.handle_command(cosmos_transport::InterfaceCommand::Start)?;
                    for event in start_events {
                        events.extend(ServerCoordinator::map_interface_event(name, event));
                    }
                }
                self.state = ServerState::Running;
                events.push(ServerEvent::StateChanged(ServerState::Running));
            }
            ServerCommand::Cancel => {
                for (name, interface) in &mut self.interfaces {
                    let interface_events =
                        interface.handle_command(cosmos_transport::InterfaceCommand::Cancel)?;
                    for event in interface_events {
                        events.extend(ServerCoordinator::map_interface_event(name, event));
                    }
                }
                self.state = ServerState::Stopped;
                events.push(ServerEvent::StateChanged(ServerState::Stopped));
            }
        }
        for event in &events {
            let _ = self.event_queue.push(event.clone());
        }
        Ok(events)
    }

    fn map_interface_event(
        name: &str,
        event: cosmos_transport::InterfaceEvent,
    ) -> Vec<ServerEvent> {
        match event {
            cosmos_transport::InterfaceEvent::StateChanged(state) => {
                vec![ServerEvent::InterfaceStateChanged(name.to_string(), state)]
            }
            cosmos_transport::InterfaceEvent::Error(error) => {
                if let Some(diagnostic) = error.diagnostic() {
                    vec![ServerEvent::Diagnostic(diagnostic)]
                } else {
                    vec![ServerEvent::InterfaceError(name.to_string(), error)]
                }
            }
            cosmos_transport::InterfaceEvent::Received(bytes) => {
                vec![ServerEvent::Diagnostic(Diagnostic {
                    severity: DiagnosticSeverity::Warning,
                    message: format!(
                        "interface '{name}' received {} bytes; packet identification not requested",
                        bytes.len()
                    ),
                    location: ServerCoordinator::server_location(),
                })]
            }
            cosmos_transport::InterfaceEvent::Sent(bytes) => {
                vec![ServerEvent::Diagnostic(Diagnostic {
                    severity: DiagnosticSeverity::Warning,
                    message: format!("interface '{name}' sent {} bytes", bytes.len()),
                    location: ServerCoordinator::server_location(),
                })]
            }
        }
    }

    fn server_location() -> SourceLocation {
        SourceLocation {
            path: "server".into(),
            line: 1,
            column: 1,
        }
    }

    pub fn send_command(
        &mut self,
        target: &str,
        packet: &str,
        parameters: &HashMap<String, PacketValue>,
    ) -> Result<EncodedPacket, ServerError> {
        let project = self.project.as_ref().ok_or_else(|| {
            ServerError::new(
                TransportErrorKind::InvalidConfiguration,
                "server project model is not loaded",
            )
        })?;
        let encoded = encode_command_from_project(project, target, packet, parameters);
        if let Some(value) = encoded.value {
            let identity = value.identity.clone();
            for (interface_name, routes) in &self.interface_routes {
                if routes
                    .iter()
                    .any(|route| route.eq_ignore_ascii_case(target))
                {
                    if let Some(interface) = self.interfaces.get_mut(interface_name) {
                        interface
                            .lifecycle
                            .enqueue_send(&value.buffer)
                            .map_err(|error| ServerError {
                                kind: error.kind,
                                message: error.message,
                                location: error.location,
                            })?;
                    }
                }
            }
            let event = ServerEvent::CommandSent(identity, value.buffer.clone());
            let _ = self.event_queue.push(event);
            Ok(value)
        } else {
            let diagnostic = encoded.diagnostics.into_iter().next().ok_or_else(|| {
                ServerError::new(TransportErrorKind::InvalidFrame, "encode failed")
            })?;
            self.diagnostics.push(diagnostic.clone());
            Err(ServerError {
                kind: TransportErrorKind::InvalidFrame,
                message: diagnostic.message,
                location: Some(diagnostic.location),
            })
        }
    }

    pub fn process_telemetry(
        &mut self,
        target: &str,
        packet: &str,
        buffer: &[u8],
        request: DecodeTelemetryRequest,
    ) -> Result<DecodedPacket, ServerError> {
        let project = self.project.as_ref().ok_or_else(|| {
            ServerError::new(
                TransportErrorKind::InvalidConfiguration,
                "server project model is not loaded",
            )
        })?;
        let decoded = decode_telemetry_from_project(project, target, packet, buffer, &request);
        let decoded_packet = decoded.value.ok_or_else(|| {
            let diagnostic = decoded
                .diagnostics
                .into_iter()
                .next()
                .unwrap_or_else(|| Diagnostic {
                    severity: DiagnosticSeverity::Error,
                    message: "telemetry decode failed".to_string(),
                    location: ServerCoordinator::server_location(),
                });
            self.diagnostics.push(diagnostic.clone());
            ServerError {
                kind: TransportErrorKind::InvalidFrame,
                message: diagnostic.message,
                location: Some(diagnostic.location),
            }
        })?;

        let packet_definition = project
            .packets
            .iter()
            .find(|candidate| {
                candidate.target.eq_ignore_ascii_case(target)
                    && candidate.name.eq_ignore_ascii_case(packet)
            })
            .ok_or_else(|| ServerError::new(TransportErrorKind::InvalidFrame, "unknown packet"))?;
        let mut limits_transitions = Vec::new();
        {
            let runtime = self
                .packet_runtime
                .entry(decoded_packet.identity.clone())
                .or_default();
            update_packet_runtime(
                packet_definition,
                runtime,
                request.receive_time_seconds,
                request.packet_time_seconds,
            );
            let packet_counter = self
                .packet_counters
                .entry(decoded_packet.identity.clone())
                .or_insert(0);
            *packet_counter = packet_counter.saturating_add(1);

            for item in &packet_definition.items {
                if let Some(value) = decoded_packet
                    .values
                    .converted
                    .get(&item.name.to_ascii_uppercase())
                {
                    let item_name = item.name.to_ascii_uppercase();
                    let item_counter = self
                        .item_counters
                        .entry((decoded_packet.identity.clone(), item_name.clone()))
                        .or_insert(0);
                    *item_counter = item_counter.saturating_add(1);
                    let numeric = match value {
                        PacketValue::Integer(value) => *value as f64,
                        PacketValue::Unsigned(value) => *value as f64,
                        PacketValue::Float(value) => *value,
                        PacketValue::String(_) | PacketValue::Array(_) => continue,
                    };
                    let state = runtime.items.entry(item_name.clone()).or_default();
                    let previous = state.limits_state;
                    match evaluate_limits(item, numeric, None, state) {
                        Ok(current) => {
                            if previous != current {
                                let transition = LimitsTransition {
                                    packet: decoded_packet.identity.clone(),
                                    item: item_name,
                                    previous,
                                    current,
                                    value: Some(value.clone()),
                                };
                                limits_transitions.push(transition);
                            }
                        }
                        Err(error) => {
                            let diagnostic = error.diagnostic(item.location.clone());
                            self.diagnostics.push(diagnostic.clone());
                            let event = ServerEvent::Diagnostic(diagnostic);
                            let _ = self.event_queue.push(event);
                        }
                    }
                }
            }
            for processor in &packet_definition.processors {
                if let Err(error) = update_processor(
                    packet_definition,
                    &processor.name,
                    &decoded_packet.values.raw,
                    runtime,
                ) {
                    let diagnostic = error.diagnostic(processor.location.clone());
                    self.diagnostics.push(diagnostic.clone());
                    let event = ServerEvent::Diagnostic(diagnostic);
                    let _ = self.event_queue.push(event);
                }
            }
        }
        for transition in limits_transitions {
            let _ = self.publish_event(ServerEvent::LimitsTransition(transition));
        }
        let runtime = self
            .packet_runtime
            .get(&decoded_packet.identity)
            .cloned()
            .unwrap_or_default();
        let event = ServerEvent::TelemetryReceived(decoded_packet.clone());
        let _ = self.publish_event(event);
        let limits_event =
            ServerEvent::LimitsChanged(decoded_packet.identity.clone(), runtime.clone());
        let _ = self.publish_event(limits_event);
        Ok(decoded_packet)
    }

    pub fn mark_stale(&mut self, target: &str, packet: &str) -> Result<(), ServerError> {
        let identity = PacketIdentity {
            target: target.to_string(),
            packet: packet.to_string(),
            kind: cosmos_model::PacketKind::Telemetry,
        };
        let runtime = self.packet_runtime.entry(identity).or_default();
        mark_packet_stale(runtime);
        Ok(())
    }

    pub fn mark_item_stale(
        &mut self,
        target: &str,
        packet: &str,
        item: &str,
    ) -> Result<(), ServerError> {
        let identity = PacketIdentity {
            target: target.to_string(),
            packet: packet.to_string(),
            kind: cosmos_model::PacketKind::Telemetry,
        };
        let runtime = self.packet_runtime.entry(identity).or_default();
        if let Some(state) = runtime.items.get_mut(&item.to_ascii_uppercase()) {
            state.stale = true;
            state.limits_state = LimitsState::Stale;
        } else {
            runtime
                .items
                .entry(item.to_ascii_uppercase())
                .or_insert_with(cosmos_codec::ItemRuntimeState::default);
            let state = runtime
                .items
                .get_mut(&item.to_ascii_uppercase())
                .expect("item runtime state was inserted");
            state.stale = true;
            state.limits_state = LimitsState::Stale;
        }
        Ok(())
    }

    pub fn poll_replay(
        &mut self,
        replay: &mut PacketReplay,
    ) -> Result<Vec<ServerEvent>, ServerError> {
        let packets = replay.step().map_err(|error| ServerError {
            kind: TransportErrorKind::InvalidFrame,
            message: error.message,
            location: error.location,
        })?;
        let mut events = Vec::new();
        for replay_packet in packets {
            let record = replay_packet.record;
            match replay.summary().metadata.log_type {
                PacketLogType::Tlm => {
                    let packet = self.process_telemetry(
                        &record.target,
                        &record.packet,
                        &record.buffer,
                        DecodeTelemetryRequest {
                            packet_time_seconds: Some(record.received_time.unix_seconds()),
                            receive_time_seconds: Some(record.received_time.unix_seconds()),
                            received_count: replay_packet.index as u64 + 1,
                            packet_count: replay_packet.index as u64 + 1,
                        },
                    )?;
                    events.push(ServerEvent::TelemetryReceived(packet));
                }
                PacketLogType::Cmd => {
                    for (interface_name, routes) in &self.interface_routes {
                        if routes
                            .iter()
                            .any(|route| route.eq_ignore_ascii_case(&record.target))
                        {
                            if let Some(interface) = self.interfaces.get_mut(interface_name) {
                                interface.lifecycle.enqueue_send(&record.buffer).map_err(
                                    |error| ServerError {
                                        kind: error.kind,
                                        message: error.message,
                                        location: error.location,
                                    },
                                )?;
                            }
                        }
                    }
                    let identity = PacketIdentity {
                        target: record.target,
                        packet: record.packet,
                        kind: cosmos_model::PacketKind::Command,
                    };
                    events.push(ServerEvent::CommandSent(identity, record.buffer));
                }
            }
        }
        Ok(events)
    }

    pub fn poll_interface(
        &mut self,
        name: &str,
        buffer_size: usize,
    ) -> Result<Vec<ServerEvent>, ServerError> {
        let interface = self.interfaces.get_mut(name).ok_or_else(|| {
            ServerError::new(
                TransportErrorKind::Disconnected,
                format!("unknown interface '{name}'"),
            )
        })?;
        let transport_events = interface.poll_receive(buffer_size)?;
        let mut events = Vec::new();
        for event in transport_events {
            events.extend(ServerCoordinator::map_interface_event(name, event));
        }
        Ok(events)
    }

    pub fn next_event(&mut self) -> Option<ServerEvent> {
        self.event_queue.pop()
    }

    pub fn graceful_shutdown(&mut self) -> Result<Vec<ServerEvent>, ServerError> {
        self.state = ServerState::Stopping;
        let mut events = vec![ServerEvent::StateChanged(ServerState::Stopping)];
        for (name, interface) in &mut self.interfaces {
            interface.graceful_shutdown()?;
            events.push(ServerEvent::InterfaceStateChanged(
                name.clone(),
                ConnectionState::Stopped,
            ));
        }
        self.state = ServerState::Stopped;
        events.push(ServerEvent::StateChanged(ServerState::Stopped));
        Ok(events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cosmos_transport::{InMemoryStream, InterfaceConfig, InterfaceErrorPolicy};
    use std::time::Duration;

    fn interface_config(name: &str) -> InterfaceConfig {
        InterfaceConfig {
            name: name.to_string(),
            reconnect_delay: Duration::from_millis(1),
            read_timeout: Duration::from_millis(1),
            write_timeout: Duration::from_millis(1),
            reconnect_attempt_limit: 2,
            receive_queue_capacity: 4,
            send_queue_capacity: 4,
            error_policy: InterfaceErrorPolicy::Retry,
            location: None,
        }
    }

    #[test]
    fn bounded_queue_rejects_zero_and_overflow() {
        let mut queue = BoundedServerQueue::<u8>::new(1).unwrap();
        queue.push(1).unwrap();
        assert!(queue.is_full());
        assert!(queue.push(2).is_err());
        assert_eq!(queue.pop(), Some(1));
        assert!(BoundedServerQueue::<u8>::new(0).is_err());
    }

    #[test]
    fn coordinator_starts_stops_restarts_and_cancels_interfaces() {
        let mut coordinator = ServerCoordinator::new(None, 16).unwrap();
        coordinator
            .add_interface(
                "INST_INT",
                interface_config("INST_INT"),
                Box::new(InMemoryStream::new()),
            )
            .unwrap();

        let events = coordinator.handle_command(ServerCommand::Start).unwrap();
        assert_eq!(coordinator.state, ServerState::Running);
        assert!(events
            .iter()
            .any(|event| matches!(event, ServerEvent::StateChanged(ServerState::Running))));
        assert_eq!(
            coordinator.interfaces["INST_INT"].status().state,
            ConnectionState::Connected
        );

        coordinator.handle_command(ServerCommand::Restart).unwrap();
        assert_eq!(coordinator.state, ServerState::Running);

        coordinator.handle_command(ServerCommand::Stop).unwrap();
        assert_eq!(coordinator.state, ServerState::Stopped);
        assert_eq!(
            coordinator.interfaces["INST_INT"].status().state,
            ConnectionState::Stopped
        );

        coordinator.handle_command(ServerCommand::Cancel).unwrap();
        assert_eq!(coordinator.state, ServerState::Stopped);
    }

    #[test]
    fn missing_project_rejects_command_and_telemetry() {
        let mut coordinator = ServerCoordinator::new(None, 4).unwrap();
        let command_error = coordinator
            .send_command("INST", "COLLECT", &HashMap::new())
            .unwrap_err();
        assert_eq!(command_error.kind, TransportErrorKind::InvalidConfiguration);
        assert!(coordinator.diagnostics.is_empty());

        let telemetry_error = coordinator
            .process_telemetry(
                "INST",
                "HEALTH_STATUS",
                &[0u8; 64],
                DecodeTelemetryRequest::default(),
            )
            .unwrap_err();
        assert_eq!(
            telemetry_error.kind,
            TransportErrorKind::InvalidConfiguration
        );
    }

    #[test]
    fn routes_and_router_state_are_preserved() {
        let mut coordinator = ServerCoordinator::new(None, 4).unwrap();
        coordinator.route_interface("INST_INT", "INST");
        coordinator.route_interface("INST_INT", "INST");
        assert_eq!(
            coordinator.interface_routes["INST_INT"],
            vec!["INST".to_string()]
        );

        let mut router = ServerRouter::new("INST_ROUTER");
        router.add_route("INST");
        router.add_route("INST");
        assert!(router.route_packet("inst"));
        router.remove_route("INST");
        assert!(!router.route_packet("INST"));
    }

    #[test]
    fn stale_packet_state_is_recorded() {
        let mut coordinator = ServerCoordinator::new(None, 4).unwrap();
        coordinator.mark_stale("INST", "HEALTH_STATUS").unwrap();
        let runtime = coordinator
            .packet_runtime
            .values()
            .next()
            .expect("stale packet runtime exists");
        assert!(runtime.stale);
    }

    #[test]
    fn interface_send_queue_rejects_overflow() {
        let config = InterfaceConfig {
            send_queue_capacity: 1,
            receive_queue_capacity: 1,
            ..interface_config("INST_INT")
        };
        let mut interface = ServerInterface::new(config, Box::new(InMemoryStream::new())).unwrap();
        interface.lifecycle.enqueue_send(&[1]).unwrap();
        assert!(interface.lifecycle.enqueue_send(&[2]).is_err());
    }

    #[test]
    fn receive_and_command_interface_commands_are_bounded() {
        let mut coordinator = ServerCoordinator::new(None, 8).unwrap();
        coordinator
            .add_interface(
                "STREAM",
                interface_config("STREAM"),
                Box::new(InMemoryStream::new()),
            )
            .unwrap();
        coordinator.handle_command(ServerCommand::Start).unwrap();
        let events = coordinator.poll_interface("STREAM", 32).unwrap();
        assert!(events
            .iter()
            .all(|event| !matches!(event, ServerEvent::LimitsChanged(_, _))));
        let shutdown = coordinator.graceful_shutdown().unwrap();
        assert_eq!(
            shutdown.last(),
            Some(&ServerEvent::StateChanged(ServerState::Stopped))
        );
    }

    #[test]
    fn replay_packet_uses_server_telemetry_path() {
        let fixture = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("corpus/fixtures/cosmos-4.5.2/demo");
        let loaded = cosmos_model::load_project_model(&fixture);
        let project = loaded.project.expect("demo project loads");
        let mut coordinator = ServerCoordinator::new(Some(project), 16).unwrap();
        let replay_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("corpus/golden/packet_logs/phase0.bin");
        let mut replay =
            PacketReplay::open(replay_path, cosmos_replay::ReplayTimingMode::Immediate, 4).unwrap();
        replay
            .handle_command(cosmos_replay::ReplayCommand::Start)
            .unwrap();

        let events = coordinator.poll_replay(&mut replay).unwrap();
        assert!(events
            .iter()
            .any(|event| matches!(event, ServerEvent::TelemetryReceived(_))));
    }

    #[test]
    fn packet_and_item_counters_and_limits_events_are_recorded() {
        let fixture = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("corpus/fixtures/cosmos-4.5.2/demo");
        let loaded = cosmos_model::load_project_model(&fixture);
        let project = loaded.project.expect("demo project loads");
        let mut coordinator = ServerCoordinator::new(Some(project), 64).unwrap();
        let replay_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("corpus/golden/packet_logs/phase0.bin");
        let mut replay =
            PacketReplay::open(replay_path, cosmos_replay::ReplayTimingMode::Immediate, 4).unwrap();
        replay
            .handle_command(cosmos_replay::ReplayCommand::Start)
            .unwrap();

        let events = coordinator.poll_replay(&mut replay).unwrap();
        assert!(events
            .iter()
            .any(|event| matches!(event, ServerEvent::TelemetryReceived(_))));

        assert!(coordinator
            .packet_counters
            .values()
            .any(|count| *count == 1));
        assert!(coordinator.item_counters.values().any(|count| *count >= 1));
        assert!(coordinator
            .packet_runtime
            .values()
            .any(|runtime| !runtime.items.is_empty()));
    }

    #[test]
    fn stale_item_and_router_backpressure_are_explicit() {
        let mut coordinator = ServerCoordinator::new(None, 1).unwrap();
        coordinator
            .mark_item_stale("INST", "HEALTH_STATUS", "TEMP1")
            .unwrap();
        let identity = PacketIdentity {
            target: "INST".to_string(),
            packet: "HEALTH_STATUS".to_string(),
            kind: cosmos_model::PacketKind::Telemetry,
        };
        let runtime = coordinator.packet_runtime.get(&identity).unwrap();
        assert!(runtime.items["TEMP1"].stale);
        assert_eq!(runtime.items["TEMP1"].limits_state, LimitsState::Stale);

        let mut router = ServerRouter::new("INST_ROUTER");
        router.add_route("INST");
        assert_eq!(router.route_count("INST"), 1);
        router.duplicate_delivery = true;
        router.add_route("INST");
        assert_eq!(router.route_count("INST"), 1);
        router.enabled = false;
        assert_eq!(router.route_count("INST"), 0);

        assert!(coordinator
            .publish_event(ServerEvent::StateChanged(ServerState::Running))
            .is_ok());
        let second = coordinator.publish_event(ServerEvent::StateChanged(ServerState::Stopped));
        assert!(second.is_err());
        assert!(coordinator
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.message.contains("backpressure")));
    }
}

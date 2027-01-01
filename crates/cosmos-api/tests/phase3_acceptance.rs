use std::fs;
use std::path::{Path, PathBuf};

use cosmos_api::CosmosApi;
use cosmos_replay::{PacketLogReader, PacketReplay, ReplayCommand, ReplayTimingMode};
use cosmos_server::{ServerCommand, ServerCoordinator};
use serde_json::Value;

fn repository_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR").to_string()).join("../..")
}

fn fixture_root() -> PathBuf {
    repository_root().join("corpus/fixtures/cosmos-4.5.2/demo")
}

fn golden_root() -> PathBuf {
    repository_root().join("corpus/golden")
}

fn read_jsonl(path: &Path) -> Vec<Value> {
    fs::read_to_string(path)
        .expect("golden JSONL should be readable")
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).expect("golden line should be JSON"))
        .collect()
}

#[test]
fn packet_log_golden_acceptance_matches_metadata_and_packets() {
    let golden = &read_jsonl(&golden_root().join("packet_logs.jsonl"))[0];
    let binary = repository_root().join(
        golden["file"]
            .as_str()
            .unwrap()
            .replace("golden/", "corpus/golden/"),
    );
    let summary = PacketLogReader::read_all(&binary).unwrap();

    assert_eq!(summary.size, golden["size"].as_u64().unwrap());
    assert_eq!(summary.sha256, golden["sha256"].as_str().unwrap());
    assert_eq!(
        summary.metadata.configuration_name,
        golden["configuration_name"].as_str().unwrap()
    );
    assert_eq!(
        summary.metadata.hostname,
        golden["hostname"].as_str().unwrap()
    );

    let golden_packets = golden["packets"].as_array().unwrap();
    assert_eq!(summary.records.len(), golden_packets.len());
    assert_eq!(summary.offsets, vec![128, 340]);

    for (rust_record, golden_packet) in summary.records.iter().zip(golden_packets) {
        assert_eq!(
            rust_record.target,
            golden_packet["target"].as_str().unwrap()
        );
        assert_eq!(
            rust_record.packet,
            golden_packet["packet"].as_str().unwrap()
        );
        assert_eq!(
            rust_record.received_time.unix_seconds(),
            1_704_067_200.123456
        );
        assert_eq!(
            rust_record.buffer,
            hex_to_bytes(golden_packet["buffer_hex"].as_str().unwrap())
        );
    }
}

fn hex_to_bytes(hex: &str) -> Vec<u8> {
    hex.as_bytes()
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

#[test]
fn replay_golden_acceptance_matches_offsets_and_packet_order() {
    let golden = &read_jsonl(&golden_root().join("replay_sequences.jsonl"))[0];
    let binary = golden_root().join("packet_logs/phase0.bin");
    let mut replay = PacketReplay::open(binary, ReplayTimingMode::Recorded, 4).unwrap();
    let first_packets = replay.handle_command(ReplayCommand::Start).unwrap();

    let golden_offsets: Vec<usize> = golden["offsets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|offset| offset.as_u64().unwrap() as usize)
        .collect();
    let golden_sequence = golden["sequence"].as_array().unwrap();
    let mut actual_offsets = Vec::new();
    let mut actual_sequence = Vec::new();
    for packet in first_packets {
        actual_offsets.push(packet.offset);
        actual_sequence.push((packet.record.target, packet.record.packet));
    }

    loop {
        let packets = replay.step().unwrap();
        if packets.is_empty() {
            break;
        }
        for packet in packets {
            actual_offsets.push(packet.offset);
            actual_sequence.push((packet.record.target, packet.record.packet));
        }
    }

    assert_eq!(actual_offsets, golden_offsets);
    assert_eq!(actual_sequence.len(), golden_sequence.len());
    for (actual, golden_packet) in actual_sequence.iter().zip(golden_sequence) {
        assert_eq!(actual.0, golden_packet["target"].as_str().unwrap());
        assert_eq!(actual.1, golden_packet["packet"].as_str().unwrap());
    }
}

#[test]
fn server_api_golden_acceptance_matches_selected_shapes() {
    let golden = &read_jsonl(&golden_root().join("server_api_responses.jsonl"))[0];
    let mut api = CosmosApi::load_project(fixture_root()).unwrap();

    assert_eq!(
        api.execute_json("get_target_list", &[])
            .unwrap()
            .value
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_str().unwrap())
            .collect::<Vec<_>>(),
        golden["get_target_list"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_str().unwrap())
            .collect::<Vec<_>>()
    );

    let command_response = api
        .execute_json("get_cmd_list", &[serde_json::json!("INST")])
        .unwrap();
    assert_eq!(command_response.value, golden["get_cmd_list"]);

    let telemetry_response = api
        .execute_json("get_tlm_list", &[serde_json::json!("INST")])
        .unwrap();
    assert_eq!(telemetry_response.value, golden["get_tlm_list"]);

    let parameter_response = api
        .execute_json(
            "get_cmd_param_list",
            &[serde_json::json!("INST"), serde_json::json!("COLLECT")],
        )
        .unwrap();
    assert_eq!(parameter_response.value, golden["get_cmd_param_list"]);

    let item_response = api
        .execute_json(
            "get_tlm_item_list",
            &[
                serde_json::json!("INST"),
                serde_json::json!("HEALTH_STATUS"),
            ],
        )
        .unwrap();
    assert_eq!(item_response.value, golden["get_tlm_item_list"]);
}

#[test]
fn server_lifecycle_acceptance_is_cancellation_safe() {
    let mut api = CosmosApi::load_project(fixture_root()).unwrap();
    let project = api.project().clone();
    let mut server = ServerCoordinator::new(Some(project), 8).unwrap();

    let start_events = server.handle_command(ServerCommand::Start).unwrap();
    assert!(start_events.iter().any(|event| matches!(
        event,
        cosmos_server::ServerEvent::StateChanged(cosmos_server::ServerState::Running)
    )));
    let restart_events = server.handle_command(ServerCommand::Restart).unwrap();
    assert!(restart_events.iter().any(|event| matches!(
        event,
        cosmos_server::ServerEvent::StateChanged(cosmos_server::ServerState::Running)
    )));
    let cancel_events = server.handle_command(ServerCommand::Cancel).unwrap();
    assert!(cancel_events.iter().any(|event| matches!(
        event,
        cosmos_server::ServerEvent::StateChanged(cosmos_server::ServerState::Stopped)
    )));

    api.attach_server(server);
    assert!(api.execute_json("start_server", &[]).is_ok());
    assert!(api.execute_json("stop_server", &[]).is_ok());
}

#[test]
fn negative_acceptance_rejects_malformed_replay_api_and_queue_state() {
    let mut replay = PacketReplay::open(
        golden_root().join("packet_logs/phase0.bin"),
        ReplayTimingMode::Recorded,
        4,
    )
    .unwrap();
    assert!(replay
        .handle_command(ReplayCommand::SeekOffset(999))
        .is_err());
    assert!(replay
        .handle_command(ReplayCommand::SeekIndex(999))
        .is_err());
    assert!(PacketReplay::open(
        golden_root().join("packet_logs/phase0.bin"),
        ReplayTimingMode::Immediate,
        0,
    )
    .is_err());

    let mut api = CosmosApi::load_project(fixture_root()).unwrap();
    assert!(api.execute_json("get_cmd_list", &[]).is_err());
    assert!(api.execute_json("unknown_method", &[]).is_err());
    assert!(api
        .execute_json(
            "get_tlm_packet",
            &[
                serde_json::json!("INST"),
                serde_json::json!("HEALTH_STATUS"),
                serde_json::json!("GG")
            ],
        )
        .is_err());
    assert!(api.execute_json("get_server_state", &[]).is_err());
}

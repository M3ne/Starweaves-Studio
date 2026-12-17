use cosmos_model::{load_project_model, ByteOrder, DataType, PacketKind};
use serde_json::{json, Value};
use std::{collections::BTreeMap, fs, path::Path};

#[test]
fn packet_models_match_ruby_snapshot_fields() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus");
    let mut differences = Vec::new();

    for fixture in ["demo", "install"] {
        let golden_path = root
            .join("golden")
            .join(format!("packet_model_{fixture}.jsonl"));
        let golden: Value =
            serde_json::from_str(&fs::read_to_string(golden_path).unwrap()).unwrap();
        assert_eq!(golden["fixture"], fixture);
        assert!(
            !golden["packets"].as_array().unwrap().is_empty(),
            "{fixture}: Ruby packet snapshot is empty"
        );
        let loaded = load_project_model(root.join("fixtures/cosmos-4.5.2").join(fixture));
        assert!(loaded.diagnostics.is_empty(), "{:?}", loaded.diagnostics);
        let project = loaded.project.unwrap();
        let mut rust_packets = BTreeMap::new();
        for packet in &project.packets {
            let kind = match packet.kind {
                PacketKind::Command => "COMMAND",
                PacketKind::Telemetry => "TELEMETRY",
            };
            let key = (packet.target.as_str(), kind, packet.name.as_str());
            assert!(
                rust_packets.insert(key, packet).is_none(),
                "duplicate {key:?}"
            );
        }

        for packet in golden["packets"].as_array().unwrap() {
            for field in [
                "target",
                "kind",
                "name",
                "description",
                "length_bits",
                "byte_order",
                "items",
            ] {
                assert!(
                    packet.get(field).is_some(),
                    "{fixture}: missing packet field {field}"
                );
            }
            let target = packet["target"].as_str().unwrap();
            let kind = packet["kind"].as_str().unwrap();
            let name = packet["name"].as_str().unwrap();
            let key = (target, kind, name);
            let Some(actual) = rust_packets.remove(&key) else {
                differences.push(format!("{fixture} {key:?}: missing packet"));
                continue;
            };
            for (field, value) in [
                ("description", json!(actual.description)),
                ("length_bits", json!(actual.length_bits)),
                (
                    "byte_order",
                    json!(match actual.byte_order {
                        ByteOrder::BigEndian => "BIG_ENDIAN",
                        ByteOrder::LittleEndian => "LITTLE_ENDIAN",
                    }),
                ),
            ] {
                if packet[field] != value {
                    differences.push(format!(
                        "{fixture} {key:?} {field}: Ruby {} Rust {value}",
                        packet[field]
                    ));
                }
            }
            let mut ruby_items = BTreeMap::new();
            for item in packet["items"].as_array().unwrap() {
                for field in [
                    "name",
                    "description",
                    "bit_offset",
                    "bit_size",
                    "data_type",
                    "array_size",
                    "id_value",
                    "required",
                    "states",
                    "units",
                    "units_full",
                    "format_string",
                ] {
                    assert!(
                        item.get(field).is_some(),
                        "{fixture} {key:?}: missing item field {field}"
                    );
                }
                let name = item["name"].as_str().unwrap();
                assert!(
                    ruby_items.insert(name, item).is_none(),
                    "{fixture} {key:?}: duplicate {name}"
                );
            }
            for name in ruby_items.keys() {
                if !actual.items.iter().any(|item| item.name == *name) {
                    differences.push(format!("{fixture} {key:?} {name}: missing item"));
                }
            }
            for item in &actual.items {
                let Some(reference) = ruby_items.get(item.name.as_str()) else {
                    differences.push(format!(
                        "{fixture} {key:?} {}: missing Ruby item",
                        item.name
                    ));
                    continue;
                };
                let data_type = match item.data_type {
                    DataType::Uint => "UINT",
                    DataType::Int => "INT",
                    DataType::Float => "FLOAT",
                    DataType::String => "STRING",
                    DataType::Block => "BLOCK",
                    DataType::Derived => "DERIVED",
                };
                for (field, value) in [
                    ("description", json!(item.description)),
                    ("bit_offset", json!(item.bit_offset)),
                    ("bit_size", json!(item.bit_size)),
                    ("data_type", json!(data_type)),
                    ("array_size", json!(item.array_size_bits)),
                    ("required", json!(item.required)),
                    ("units", json!(item.units.as_ref().map(|u| &u.abbreviation))),
                    ("units_full", json!(item.units.as_ref().map(|u| &u.name))),
                    ("format_string", json!(item.format_string)),
                ] {
                    if reference[field] != value {
                        differences.push(format!(
                            "{fixture} {key:?} {} {field}: Ruby {} Rust {value}",
                            item.name, reference[field]
                        ));
                    }
                }
                let id_value = item.id_value.as_ref().map(|value| {
                    if matches!(item.data_type, DataType::Uint | DataType::Int) {
                        value
                            .strip_prefix("0x")
                            .and_then(|hex| i64::from_str_radix(hex, 16).ok())
                            .or_else(|| value.parse::<i64>().ok())
                            .map(Value::from)
                            .unwrap_or_else(|| json!(value))
                    } else {
                        json!(value)
                    }
                });
                if reference["id_value"] != json!(id_value) {
                    differences.push(format!(
                        "{fixture} {key:?} {} id_value: Ruby {} Rust {}",
                        item.name,
                        reference["id_value"],
                        json!(id_value)
                    ));
                }
                let states: BTreeMap<_, _> = item
                    .states
                    .iter()
                    .map(|state| {
                        let value = match item.data_type {
                            DataType::Uint | DataType::Int => {
                                if let Some(hex) = state.value.strip_prefix("0x") {
                                    i64::from_str_radix(hex, 16).ok().map(Value::from)
                                } else {
                                    state.value.parse::<i64>().ok().map(Value::from)
                                }
                                .unwrap_or_else(|| json!(state.value))
                            }
                            _ => json!(state.value),
                        };
                        (state.name.clone(), value)
                    })
                    .collect();
                let states = if states.is_empty() {
                    Value::Null
                } else {
                    json!(states)
                };
                if reference["states"] != states {
                    differences.push(format!(
                        "{fixture} {key:?} {} states: Ruby {} Rust {states}",
                        item.name, reference["states"]
                    ));
                }
            }
        }
        for key in rust_packets.keys() {
            differences.push(format!("{fixture} {key:?}: missing Ruby packet"));
        }
    }

    differences.sort();
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

use cosmos_model::{
    load_project_model, parse_packet_file, resolve_numeric_constraint, ByteOrder,
    ConversionDefinition, DataType, ItemDefinition, ItemKind, NumericConstraint, PacketKind,
    ProcessorDefinition,
};
use serde_json::{json, Value};
use std::{collections::BTreeMap, fs, path::Path};

fn class_name(name: &str) -> String {
    if let Some(filename) = name.strip_suffix(".rb") {
        filename
            .rsplit(['/', '\\'])
            .next()
            .expect("conversion filename")
            .split('_')
            .map(|part| {
                let mut chars = part.chars();
                chars
                    .next()
                    .map(|first| first.to_ascii_uppercase().to_string() + chars.as_str())
                    .unwrap_or_default()
            })
            .collect::<String>()
    } else {
        name.to_string()
    }
}

fn named_conversion(name: &str, arguments: &[String]) -> Value {
    json!({"kind": "named", "class": class_name(name), "arguments": arguments})
}

fn limits_snapshot(item: &ItemDefinition) -> Value {
    let Some(last) = item.limits.last() else {
        return Value::Null;
    };
    let mut sets = BTreeMap::new();
    for limits in &item.limits {
        let thresholds: Vec<f64> = limits
            .thresholds
            .iter()
            .map(|value| value.parse::<f64>().expect("limit threshold"))
            .collect();
        sets.insert(limits.name.clone(), thresholds);
    }
    let enabled = match last.enabled.as_str() {
        "ENABLED" => true,
        "DISABLED" => false,
        value => panic!("invalid limits state: {value}"),
    };
    json!({
        "sets": sets,
        "enabled": enabled,
        "persistence": last.persistence.parse::<i64>().expect("limits persistence"),
    })
}

fn limits_response_snapshot(item: &ItemDefinition) -> Value {
    item.limits_response
        .as_ref()
        .map_or(Value::Null, |response| {
            json!({
                "class": class_name(&response.class_name),
                "arguments": response.arguments,
            })
        })
}

fn processors_snapshot(processors: &[ProcessorDefinition]) -> Value {
    let mut result = BTreeMap::new();
    for processor in processors {
        let class = class_name(&processor.class_name);
        let mut arguments = processor.arguments.clone();
        if matches!(class.as_str(), "StatisticsProcessor" | "WatermarkProcessor") {
            arguments[0] = arguments[0].to_ascii_uppercase();
            let required = if class == "StatisticsProcessor" { 2 } else { 1 };
            if class == "StatisticsProcessor" {
                arguments[1] = arguments[1]
                    .parse::<i64>()
                    .expect("statistics sample count")
                    .to_string();
            }
            if arguments.len() == required {
                arguments.push("CONVERTED".to_string());
            } else {
                arguments[required] = arguments[required].to_ascii_uppercase();
            }
        }
        let name = processor.name.clone();
        let value = json!({"name": name, "class": class, "arguments": arguments});
        assert!(result.insert(name, value).is_none(), "duplicate processor");
    }
    json!(result.into_values().collect::<Vec<_>>())
}

fn apply_conversion(slot: &mut Value, conversion: &ConversionDefinition) {
    match conversion {
        ConversionDefinition::PolynomialRead { coefficients, .. }
        | ConversionDefinition::PolynomialWrite { coefficients, .. } => {
            *slot = json!({"kind": "polynomial", "coefficients": coefficients});
        }
        ConversionDefinition::NamedRead {
            name, arguments, ..
        }
        | ConversionDefinition::NamedWrite {
            name, arguments, ..
        } => *slot = named_conversion(name, arguments),
        ConversionDefinition::SegmentedRead { arguments, .. }
        | ConversionDefinition::SegmentedWrite { arguments, .. } => {
            if slot["kind"] != "segmented" {
                *slot = json!({"kind": "segmented", "segments": []});
            }
            let segments = slot["segments"].as_array_mut().expect("segments");
            let lower_bound = arguments[0].parse::<f64>().expect("segment lower bound");
            segments.push(json!({"lower_bound": lower_bound, "coefficients": &arguments[1..]}));
            segments.sort_by(|a, b| {
                b["lower_bound"]
                    .as_f64()
                    .expect("lower bound")
                    .total_cmp(&a["lower_bound"].as_f64().expect("lower bound"))
            });
        }
    }
}

fn ruby_generic_body(source: &str) -> String {
    let mut result = String::new();
    for source_line in source.lines() {
        let source_line = source_line.trim();
        if !source_line.is_empty() && !source_line.starts_with('#') {
            result.push_str(source_line);
            result.push('\n');
        }
    }
    result
}

fn conversion_snapshot(item: &ItemDefinition) -> Value {
    let mut read = Value::Null;
    let mut write = Value::Null;
    if item.source_statements.is_empty() {
        for conversion in &item.conversions {
            match conversion {
                ConversionDefinition::PolynomialRead { .. }
                | ConversionDefinition::NamedRead { .. }
                | ConversionDefinition::SegmentedRead { .. } => {
                    apply_conversion(&mut read, conversion)
                }
                _ => apply_conversion(&mut write, conversion),
            }
        }
    } else {
        for statement in &item.source_statements {
            let slot = match statement.keyword.as_str() {
                "READ_CONVERSION"
                | "POLY_READ_CONVERSION"
                | "SEG_POLY_READ_CONVERSION"
                | "GENERIC_READ_CONVERSION_START" => &mut read,
                "WRITE_CONVERSION"
                | "POLY_WRITE_CONVERSION"
                | "SEG_POLY_WRITE_CONVERSION"
                | "GENERIC_WRITE_CONVERSION_START" => &mut write,
                _ => continue,
            };
            if statement.keyword.starts_with("GENERIC_") {
                let block = item
                    .generic_conversions
                    .iter()
                    .find(|block| block.location == statement.location)
                    .expect("generic conversion block");
                let converted_type = block.arguments.first().map(|value| value.to_uppercase());
                let converted_bit_size = block
                    .arguments
                    .get(1)
                    .map(|value| value.parse::<usize>().expect("converted bit size"));
                *slot = json!({
                    "kind": "generic",
                    "body": ruby_generic_body(&block.body),
                    "converted_type": converted_type,
                    "converted_bit_size": converted_bit_size,
                });
            } else {
                let conversion = item
                    .conversions
                    .iter()
                    .find(|conversion| match conversion {
                        ConversionDefinition::PolynomialRead { location, .. }
                        | ConversionDefinition::PolynomialWrite { location, .. }
                        | ConversionDefinition::NamedRead { location, .. }
                        | ConversionDefinition::NamedWrite { location, .. }
                        | ConversionDefinition::SegmentedRead { location, .. }
                        | ConversionDefinition::SegmentedWrite { location, .. } => {
                            *location == statement.location
                        }
                    })
                    .expect("conversion definition");
                apply_conversion(slot, conversion);
            }
        }
    }
    json!({"read": read, "write": write})
}

fn state_hazards(item: &ItemDefinition) -> Value {
    let hazards = item
        .states
        .iter()
        .filter(|state| state.hazardous)
        .map(|state| (state.name.clone(), json!(state.description)))
        .collect::<BTreeMap<_, _>>();
    if hazards.is_empty() {
        Value::Null
    } else {
        json!(hazards)
    }
}

fn state_colors(item: &ItemDefinition) -> Value {
    if item.states.is_empty() {
        return Value::Null;
    }
    let colors = item
        .states
        .iter()
        .filter_map(|state| {
            state
                .color
                .as_ref()
                .map(|color| (state.name.clone(), color))
        })
        .collect::<BTreeMap<_, _>>();
    json!(colors)
}

fn metadata(values: &std::collections::HashMap<String, Vec<String>>) -> Value {
    json!(values.iter().collect::<BTreeMap<_, _>>())
}

fn default_value(item: &ItemDefinition) -> Value {
    let Some(value) = item.constraints.default_value.as_deref() else {
        return if matches!(item.kind, ItemKind::ArrayParameter) {
            json!([])
        } else {
            Value::Null
        };
    };
    match item.data_type {
        DataType::Uint | DataType::Int | DataType::Float => {
            match resolve_numeric_constraint(value, item.data_type, item.bit_size)
                .expect("numeric default")
            {
                NumericConstraint::Integer(number) => {
                    if let Ok(number) = i64::try_from(number) {
                        json!(number)
                    } else {
                        json!(u64::try_from(number).expect("JSON integer default"))
                    }
                }
                NumericConstraint::Float(number) => {
                    assert!(number.is_finite(), "non-finite JSON default");
                    json!(number)
                }
            }
        }
        DataType::String | DataType::Block => {
            let bytes = if !item.constraints.default_value_quoted
                && (value.starts_with("0x") || value.starts_with("0X"))
            {
                let hex = &value[2..];
                let hex = if hex.len() % 2 == 0 {
                    hex.to_string()
                } else {
                    format!("0{hex}")
                };
                (0..hex.len())
                    .step_by(2)
                    .map(|index| u8::from_str_radix(&hex[index..index + 2], 16).unwrap())
                    .collect::<Vec<_>>()
            } else {
                value.as_bytes().to_vec()
            };
            let hex = bytes
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>();
            json!({"bytes_hex": hex})
        }
        DataType::Derived => panic!("unexpected derived default"),
    }
}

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
        let expected_groups = golden
            .get("limits_groups")
            .and_then(Value::as_object)
            .expect("limits groups");
        let mut groups = BTreeMap::new();
        for group in &project.limits_groups {
            let items: Vec<_> = group
                .items
                .iter()
                .map(|item| [&item.target, &item.packet, &item.item])
                .collect();
            assert!(
                groups.insert(&group.name, items).is_none(),
                "{fixture}: duplicate limits group {}",
                group.name
            );
        }
        if json!(groups) != json!(expected_groups) {
            differences.push(format!(
                "{fixture} limits groups: Ruby {} Rust {}",
                json!(expected_groups),
                json!(groups)
            ));
        }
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
                "allow_short",
                "hazardous",
                "hazardous_description",
                "disabled",
                "disable_messages",
                "hidden",
                "metadata",
                "items",
                "processors",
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
            let processors = processors_snapshot(&actual.processors);
            if packet["processors"] != processors {
                differences.push(format!(
                    "{fixture} {key:?} processors: Ruby {} Rust {processors}",
                    packet["processors"]
                ));
            }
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
                ("allow_short", json!(actual.allow_short)),
                ("hazardous", json!(actual.hazardous_description.is_some())),
                ("hazardous_description", json!(actual.hazardous_description)),
                ("disabled", json!(actual.disabled)),
                ("disable_messages", json!(actual.disable_messages)),
                ("hidden", json!(actual.hidden)),
                ("metadata", metadata(&actual.metadata)),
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
                    "endianness",
                    "array_size",
                    "array_length",
                    "id_value",
                    "required",
                    "overflow",
                    "overlap",
                    "default",
                    "minimum",
                    "maximum",
                    "states",
                    "hazardous_states",
                    "state_colors",
                    "units",
                    "units_full",
                    "format_string",
                    "conversions",
                    "limits",
                    "limits_response",
                    "metadata",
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
                let conversions = conversion_snapshot(item);
                if reference["conversions"] != conversions {
                    differences.push(format!(
                        "{fixture} {key:?} {} conversions: Ruby {} Rust {conversions}",
                        item.name, reference["conversions"]
                    ));
                }
                let limits = limits_snapshot(item);
                if reference["limits"] != limits {
                    differences.push(format!(
                        "{fixture} {key:?} {} limits: Ruby {} Rust {limits}",
                        item.name, reference["limits"]
                    ));
                }
                let response = limits_response_snapshot(item);
                if reference["limits_response"] != response {
                    differences.push(format!(
                        "{fixture} {key:?} {} limits response: Ruby {} Rust {response}",
                        item.name, reference["limits_response"]
                    ));
                }
                for (field, value) in [
                    ("description", json!(item.description)),
                    ("bit_offset", json!(item.bit_offset)),
                    ("bit_size", json!(item.bit_size)),
                    ("data_type", json!(data_type)),
                    (
                        "endianness",
                        json!(match item.byte_order.unwrap_or(actual.byte_order) {
                            ByteOrder::BigEndian => "BIG_ENDIAN",
                            ByteOrder::LittleEndian => "LITTLE_ENDIAN",
                        }),
                    ),
                    ("array_size", json!(item.array_size_bits)),
                    ("array_length", json!(item.array_length)),
                    ("required", json!(item.required)),
                    (
                        "overflow",
                        json!(item.overflow.as_deref().unwrap_or("ERROR")),
                    ),
                    ("overlap", json!(item.overlap)),
                    ("units", json!(item.units.as_ref().map(|u| &u.abbreviation))),
                    ("units_full", json!(item.units.as_ref().map(|u| &u.name))),
                    ("format_string", json!(item.format_string)),
                    ("hazardous_states", state_hazards(item)),
                    ("state_colors", state_colors(item)),
                    ("metadata", metadata(&item.metadata)),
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
                let default = default_value(item);
                let ruby_default = &reference["default"];
                let matches_default = match item.data_type {
                    DataType::Float => match (ruby_default.as_f64(), default.as_f64()) {
                        (Some(expected), Some(actual)) => expected == actual,
                        _ => *ruby_default == default,
                    },
                    _ => *ruby_default == default,
                };
                if !matches_default {
                    differences.push(format!(
                        "{fixture} {key:?} {} default: Ruby {ruby_default} Rust {default}",
                        item.name
                    ));
                }
                for (field, source) in [
                    ("minimum", item.constraints.minimum.as_deref()),
                    ("maximum", item.constraints.maximum.as_deref()),
                ] {
                    if let Some(source) = source {
                        let matches =
                            match resolve_numeric_constraint(source, item.data_type, item.bit_size)
                                .expect("numeric bound")
                            {
                                NumericConstraint::Integer(actual) => {
                                    reference[field]
                                        .as_i64()
                                        .map(i128::from)
                                        .or_else(|| reference[field].as_u64().map(i128::from))
                                        == Some(actual)
                                }
                                NumericConstraint::Float(actual) => {
                                    reference[field].as_f64() == Some(actual)
                                }
                            };
                        if !matches {
                            differences.push(format!(
                                "{fixture} {key:?} {} {field}: Ruby {} Rust {source}",
                                item.name, reference[field]
                            ));
                        }
                    } else if !reference[field].is_null() {
                        differences.push(format!(
                            "{fixture} {key:?} {} {field}: Ruby {} Rust null",
                            item.name, reference[field]
                        ));
                    }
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

#[test]
fn limits_and_processors_match_ruby_cases() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let source = fs::read_to_string(root.join("phase0/limits-processors.txt")).unwrap();
    let parsed = parse_packet_file("limits-processors.txt", &source);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let packet = &parsed.packets[0];
    for fixture in ["demo", "install"] {
        let golden: Value = serde_json::from_str(
            &fs::read_to_string(
                root.join("corpus/golden")
                    .join(format!("packet_model_{fixture}.jsonl")),
            )
            .unwrap(),
        )
        .unwrap();
        let cases = &golden["limits_processor_cases"];
        assert!(cases.is_object(), "missing limits and processor cases");
        let items = cases["items"].as_array().expect("limits cases");
        assert_eq!(items.len(), 2);
        assert_eq!(items.len(), packet.items.len());
        for expected in items {
            let name = expected["name"].as_str().expect("item name");
            let item = packet
                .items
                .iter()
                .find(|item| item.name == name)
                .expect("case item");
            assert_eq!(
                limits_snapshot(item),
                expected["limits"],
                "{fixture} {name}"
            );
        }
        assert_eq!(
            processors_snapshot(&packet.processors),
            cases["processors"],
            "{fixture}"
        );
    }
}

#[test]
fn limits_response_cases_match_ruby_snapshot() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let source = fs::read_to_string(root.join("phase0/limits-responses.txt")).unwrap();
    let parsed = parse_packet_file("limits-responses.txt", &source);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let items = &parsed.packets[0].items;
    for fixture in ["demo", "install"] {
        let golden: Value = serde_json::from_str(
            &fs::read_to_string(
                root.join("corpus/golden")
                    .join(format!("packet_model_{fixture}.jsonl")),
            )
            .unwrap(),
        )
        .unwrap();
        let cases = golden["limits_response_cases"]
            .as_array()
            .expect("limits response cases");
        assert_eq!(cases.len(), 3);
        assert_eq!(cases.len(), items.len());
        for expected in cases {
            let name = expected["name"].as_str().expect("item name");
            let item = items
                .iter()
                .find(|item| item.name == name)
                .expect("case item");
            assert_eq!(
                limits_response_snapshot(item),
                expected["limits_response"],
                "{fixture} {name}"
            );
        }
    }
}

#[test]
fn conversion_cases_match_ruby_snapshot() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let source = fs::read_to_string(root.join("phase0/conversions.txt")).unwrap();
    let parsed = parse_packet_file("conversions.txt", &source);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let items = &parsed.packets[0].items;
    for fixture in ["demo", "install"] {
        let golden: Value = serde_json::from_str(
            &fs::read_to_string(
                root.join("corpus/golden")
                    .join(format!("packet_model_{fixture}.jsonl")),
            )
            .unwrap(),
        )
        .unwrap();
        let cases = golden["conversion_cases"]
            .as_array()
            .expect("conversion cases");
        assert_eq!(cases.len(), 6);
        assert_eq!(cases.len(), items.len());
        for expected in cases {
            let name = expected["name"].as_str().expect("case name");
            let item = items
                .iter()
                .find(|item| item.name == name)
                .expect("case item");
            assert_eq!(
                conversion_snapshot(item),
                expected["conversions"],
                "{fixture} {name}"
            );
        }
    }
}

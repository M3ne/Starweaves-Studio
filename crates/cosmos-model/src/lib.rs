//! Packet definition model and source-located command/telemetry parsing.

use cosmos_config::{parse_document, Diagnostic, DiagnosticSeverity, SourceLocation};
use std::collections::HashSet;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PacketKind {
    Command,
    Telemetry,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ByteOrder {
    BigEndian,
    LittleEndian,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataType {
    Uint,
    Int,
    Float,
    String,
    Block,
    Derived,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind {
    Item,
    Parameter,
    ArrayItem,
    ArrayParameter,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemDefinition {
    pub name: String,
    pub bit_offset: i64,
    pub bit_size: usize,
    pub data_type: DataType,
    pub kind: ItemKind,
    pub description: String,
    pub location: SourceLocation,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PacketDefinition {
    pub target: String,
    pub name: String,
    pub kind: PacketKind,
    pub byte_order: ByteOrder,
    pub description: String,
    pub items: Vec<ItemDefinition>,
    pub length_bits: usize,
    pub location: SourceLocation,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PacketParseResult {
    pub packets: Vec<PacketDefinition>,
    pub diagnostics: Vec<Diagnostic>,
}

fn diagnostic(message: impl Into<String>, location: SourceLocation) -> Diagnostic {
    Diagnostic {
        severity: DiagnosticSeverity::Error,
        message: message.into(),
        location,
    }
}

fn parse_usize(value: &str, location: &SourceLocation) -> Result<usize, Diagnostic> {
    value.parse::<usize>().map_err(|_| {
        diagnostic(
            format!("'{value}' is not a valid non-negative integer"),
            location.clone(),
        )
    })
}

fn parse_offset(value: &str, location: &SourceLocation) -> Result<i64, Diagnostic> {
    value.parse::<i64>().map_err(|_| {
        diagnostic(
            format!("'{value}' is not a valid integer"),
            location.clone(),
        )
    })
}

fn parse_data_type(value: &str, location: &SourceLocation) -> Result<DataType, Diagnostic> {
    match value {
        "UINT" => Ok(DataType::Uint),
        "INT" => Ok(DataType::Int),
        "FLOAT" => Ok(DataType::Float),
        "STRING" => Ok(DataType::String),
        "BLOCK" => Ok(DataType::Block),
        "DERIVED" => Ok(DataType::Derived),
        _ => Err(diagnostic(
            format!("unknown packet data type '{value}'"),
            location.clone(),
        )),
    }
}

fn parse_byte_order(value: &str, location: &SourceLocation) -> Result<ByteOrder, Diagnostic> {
    match value {
        "BIG_ENDIAN" => Ok(ByteOrder::BigEndian),
        "LITTLE_ENDIAN" => Ok(ByteOrder::LittleEndian),
        _ => Err(diagnostic(
            format!("unknown byte order '{value}'"),
            location.clone(),
        )),
    }
}

fn parse_fixed_item(
    statement: &cosmos_config::ConfigStatement,
    kind: ItemKind,
    data_type_index: usize,
) -> Result<ItemDefinition, Diagnostic> {
    let name = statement
        .arguments
        .first()
        .ok_or_else(|| diagnostic("item is missing a name", statement.location.clone()))?;
    let bit_offset = parse_offset(
        statement.arguments.get(1).ok_or_else(|| {
            diagnostic("item is missing a bit offset", statement.location.clone())
        })?,
        &statement.location,
    )?;
    let bit_size = parse_usize(
        statement
            .arguments
            .get(2)
            .ok_or_else(|| diagnostic("item is missing a bit size", statement.location.clone()))?,
        &statement.location,
    )?;
    let data_type = parse_data_type(
        statement
            .arguments
            .get(data_type_index)
            .ok_or_else(|| diagnostic("item is missing a data type", statement.location.clone()))?,
        &statement.location,
    )?;
    let description = statement.arguments.last().cloned().unwrap_or_default();

    Ok(ItemDefinition {
        name: name.clone(),
        bit_offset,
        bit_size,
        data_type,
        kind,
        description,
        location: statement.location.clone(),
    })
}

fn parse_append_item(
    statement: &cosmos_config::ConfigStatement,
    kind: ItemKind,
    data_type_index: usize,
    next_offset: usize,
) -> Result<ItemDefinition, Diagnostic> {
    let name = statement
        .arguments
        .first()
        .ok_or_else(|| diagnostic("item is missing a name", statement.location.clone()))?;
    let bit_size = parse_usize(
        statement
            .arguments
            .get(1)
            .ok_or_else(|| diagnostic("item is missing a bit size", statement.location.clone()))?,
        &statement.location,
    )?;
    let data_type = parse_data_type(
        statement
            .arguments
            .get(data_type_index)
            .ok_or_else(|| diagnostic("item is missing a data type", statement.location.clone()))?,
        &statement.location,
    )?;
    let description = statement.arguments.last().cloned().unwrap_or_default();

    Ok(ItemDefinition {
        name: name.clone(),
        bit_offset: next_offset as i64,
        bit_size,
        data_type,
        kind,
        description,
        location: statement.location.clone(),
    })
}

fn is_modifier(keyword: &str) -> bool {
    matches!(
        keyword,
        "FORMAT_STRING"
            | "UNITS"
            | "STATE"
            | "LIMITS"
            | "LIMITS_RESPONSE"
            | "READ_CONVERSION"
            | "POLY_READ_CONVERSION"
            | "POLY_WRITE_CONVERSION"
            | "GENERIC_WRITE_CONVERSION_START"
            | "GENERIC_WRITE_CONVERSION_END"
            | "REQUIRED"
            | "HAZARDOUS"
            | "OVERFLOW"
            | "OVERLAP"
            | "META"
            | "PROCESSOR"
            | "SELECT_ITEM"
            | "SELECT_PARAMETER"
            | "DELETE_ITEM"
            | "DELETE_PARAMETER"
            | "DEFAULT_VALUE"
            | "DESCRIPTION"
            | "DISABLED"
            | "DISABLE_MESSAGES"
    )
}

pub fn parse_packet_file(path: impl AsRef<Path>, source: &str) -> PacketParseResult {
    let path = path.as_ref();
    let document = parse_document(path, source);
    let mut result = PacketParseResult {
        packets: Vec::new(),
        diagnostics: document.diagnostics,
    };
    let mut packet_keys = HashSet::new();

    for statement in document.statements {
        match statement.keyword.as_str() {
            "COMMAND" | "TELEMETRY" => {
                let kind = if statement.keyword == "COMMAND" {
                    PacketKind::Command
                } else {
                    PacketKind::Telemetry
                };
                let target = statement.arguments.first();
                let name = statement.arguments.get(1);
                let byte_order = statement.arguments.get(2);
                let description = statement.arguments.get(3);

                if target.is_none() || name.is_none() || byte_order.is_none() {
                    result.diagnostics.push(diagnostic(
                        "packet declaration requires target, name, byte order, and description",
                        statement.location.clone(),
                    ));
                    continue;
                }

                let byte_order = match parse_byte_order(byte_order.unwrap(), &statement.location) {
                    Ok(value) => value,
                    Err(value) => {
                        result.diagnostics.push(value);
                        continue;
                    }
                };
                let key = format!("{}:{}:{:?}", target.unwrap(), name.unwrap(), kind);
                if !packet_keys.insert(key) {
                    result.diagnostics.push(diagnostic(
                        format!("duplicate packet '{} {}'", target.unwrap(), name.unwrap()),
                        statement.location.clone(),
                    ));
                }

                result.packets.push(PacketDefinition {
                    target: target.unwrap().clone(),
                    name: name.unwrap().clone(),
                    kind,
                    byte_order,
                    description: description.cloned().unwrap_or_default(),
                    items: Vec::new(),
                    length_bits: 0,
                    location: statement.location,
                });
            }
            "ITEM" | "PARAMETER" | "ID_ITEM" | "ID_PARAMETER" => {
                let Some(packet) = result.packets.last_mut() else {
                    result.diagnostics.push(diagnostic(
                        "item declaration has no packet",
                        statement.location.clone(),
                    ));
                    continue;
                };
                let kind = if statement.keyword == "ITEM" || statement.keyword == "ID_ITEM" {
                    ItemKind::Item
                } else {
                    ItemKind::Parameter
                };
                let data_type_index = match statement.keyword.as_str() {
                    "ITEM" | "PARAMETER" | "ID_ITEM" | "ID_PARAMETER" => 3,
                    _ => unreachable!(),
                };
                match parse_fixed_item(&statement, kind, data_type_index) {
                    Ok(item) => {
                        let end = item.bit_offset + item.bit_size as i64;
                        if end > 0 {
                            packet.length_bits = packet.length_bits.max(end as usize);
                        }
                        packet.items.push(item);
                    }
                    Err(value) => result.diagnostics.push(value),
                }
            }
            "APPEND_ITEM" | "APPEND_PARAMETER" | "APPEND_ID_ITEM" | "APPEND_ID_PARAMETER" => {
                let Some(packet) = result.packets.last_mut() else {
                    result.diagnostics.push(diagnostic(
                        "item declaration has no packet",
                        statement.location.clone(),
                    ));
                    continue;
                };
                let kind = if statement.keyword == "APPEND_ITEM"
                    || statement.keyword == "APPEND_ID_ITEM"
                {
                    ItemKind::Item
                } else {
                    ItemKind::Parameter
                };
                match parse_append_item(&statement, kind, 2, packet.length_bits) {
                    Ok(item) => {
                        packet.length_bits = packet.length_bits.saturating_add(item.bit_size);
                        packet.items.push(item);
                    }
                    Err(value) => result.diagnostics.push(value),
                }
            }
            "APPEND_ARRAY_ITEM" => {
                let Some(packet) = result.packets.last_mut() else {
                    result.diagnostics.push(diagnostic(
                        "item declaration has no packet",
                        statement.location.clone(),
                    ));
                    continue;
                };
                match parse_append_item(&statement, ItemKind::ArrayItem, 2, packet.length_bits) {
                    Ok(item) => {
                        packet.length_bits = packet.length_bits.saturating_add(item.bit_size);
                        packet.items.push(item);
                    }
                    Err(value) => result.diagnostics.push(value),
                }
            }
            "ARRAY_PARAMETER" => {
                let Some(packet) = result.packets.last_mut() else {
                    result.diagnostics.push(diagnostic(
                        "item declaration has no packet",
                        statement.location.clone(),
                    ));
                    continue;
                };
                match parse_fixed_item(&statement, ItemKind::ArrayParameter, 3) {
                    Ok(item) => {
                        let end = item.bit_offset + item.bit_size as i64;
                        if end > 0 {
                            packet.length_bits = packet.length_bits.max(end as usize);
                        }
                        packet.items.push(item);
                    }
                    Err(value) => result.diagnostics.push(value),
                }
            }
            "SELECT_TELEMETRY" | "SELECT_COMMAND" => {}
            keyword if is_modifier(keyword) => {}
            _ => result.diagnostics.push(diagnostic(
                format!("unknown packet keyword '{}'", statement.keyword),
                statement.location,
            )),
        }
    }

    for packet in &result.packets {
        let mut item_names = HashSet::new();
        for item in &packet.items {
            if !item_names.insert(item.name.as_str()) {
                result.diagnostics.push(diagnostic(
                    format!("duplicate item '{}' in packet '{}'", item.name, packet.name),
                    item.location.clone(),
                ));
            }
        }
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn parses_packet_and_items() {
        let result = parse_packet_file(
            "commands.txt",
            "COMMAND INST COLLECT BIG_ENDIAN \"Collect\"\n\
             PARAMETER VALUE 64 16 UINT 0 10 5 \"Value\"\n\
             APPEND_PARAMETER FLAG 8 UINT 0 1 0 \"Flag\"\n",
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        assert_eq!(result.packets.len(), 1);
        assert_eq!(result.packets[0].items.len(), 2);
        assert_eq!(result.packets[0].items[0].bit_offset, 64);
        assert_eq!(result.packets[0].items[1].bit_offset, 80);
    }

    #[test]
    fn reports_malformed_item_and_unknown_keyword() {
        let result = parse_packet_file(
            "telemetry.txt",
            "TELEMETRY INST STATUS BIG_ENDIAN \"Status\"\n\
             APPEND_ITEM BAD nope UINT \"Bad\"\n\
             BOGUS value\n",
        );
        assert_eq!(result.diagnostics.len(), 2);
        assert!(result.diagnostics[0]
            .message
            .contains("not a valid non-negative integer"));
        assert!(result.diagnostics[1]
            .message
            .contains("unknown packet keyword"));
    }

    #[test]
    fn reports_duplicate_item() {
        let result = parse_packet_file(
            "telemetry.txt",
            "TELEMETRY INST STATUS BIG_ENDIAN \"Status\"\n\
             APPEND_ITEM VALUE 8 UINT \"First\"\n\
             APPEND_ITEM VALUE 8 UINT \"Second\"\n",
        );
        assert!(result
            .diagnostics
            .iter()
            .any(|diagnostic| { diagnostic.message.contains("duplicate item") }));
    }

    #[test]
    fn loads_demo_packet_definitions() {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/fixtures/cosmos-4.5.2/demo/targets");
        let mut files = Vec::new();
        for target in fs::read_dir(&fixture).unwrap() {
            let cmd_tlm = target.unwrap().path().join("cmd_tlm");
            if let Ok(entries) = fs::read_dir(cmd_tlm) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.extension().and_then(|extension| extension.to_str()) == Some("txt")
                        && !path
                            .file_name()
                            .and_then(|name| name.to_str())
                            .is_some_and(|name| {
                                name.starts_with('_') || name == "limits_groups.txt"
                            })
                    {
                        files.push(path);
                    }
                }
            }
        }
        files.sort();

        let mut diagnostics = Vec::new();
        for path in files {
            let source = fs::read_to_string(&path).unwrap();
            let result = parse_packet_file(&path, &source);
            diagnostics.extend(result.diagnostics);
        }
        assert!(diagnostics.is_empty(), "{diagnostics:#?}");
    }
}

use crate::{
    diagnostic, ByteOrder, DataType, ItemDefinition, ItemKind, ModelOrigin, PacketDefinition,
    PacketKind, PacketParseResult, ValueConstraints,
};
use cosmos_config::{Diagnostic, SourceLocation};
use roxmltree::{Document, Node};
use std::collections::HashMap;
use std::path::Path;

const XTCE_NAMESPACE: &str = "http://www.omg.org/space/xtce";

fn location(path: &Path, node: Node<'_, '_>) -> SourceLocation {
    let position = node.document().text_pos_at(node.range().start);
    SourceLocation {
        path: path.to_path_buf(),
        line: position.row as usize,
        column: position.col as usize,
    }
}

fn validate(
    path: &Path,
    node: Node<'_, '_>,
    attributes: &[&str],
    children: &[&str],
    diagnostics: &mut Vec<Diagnostic>,
) {
    if node
        .tag_name()
        .namespace()
        .is_some_and(|namespace| namespace != XTCE_NAMESPACE)
    {
        diagnostics.push(diagnostic(
            "unsupported XTCE namespace",
            location(path, node),
        ));
    }
    for attribute in node.attributes() {
        if attribute.namespace().is_some() || !attributes.contains(&attribute.name()) {
            diagnostics.push(diagnostic(
                format!("unsupported XTCE attribute '{}'", attribute.name()),
                location(path, node),
            ));
        }
    }
    for child in node.children() {
        if child.is_element() && !children.contains(&child.tag_name().name()) {
            diagnostics.push(diagnostic(
                format!("unsupported XTCE element '{}'", child.tag_name().name()),
                location(path, child),
            ));
        } else if child.is_text() && !child.text().unwrap_or_default().trim().is_empty() {
            diagnostics.push(diagnostic(
                format!("unexpected text in XTCE '{}'", node.tag_name().name()),
                location(path, child),
            ));
        }
    }
}

fn required<'a>(
    path: &Path,
    node: Node<'a, '_>,
    attribute: &str,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<&'a str> {
    match node.attribute(attribute).filter(|value| !value.is_empty()) {
        Some(value) => Some(value),
        None => {
            diagnostics.push(diagnostic(
                format!("XTCE '{}' requires '{attribute}'", node.tag_name().name()),
                location(path, node),
            ));
            None
        }
    }
}

#[derive(Clone)]
struct ScalarType {
    size: usize,
    data_type: DataType,
    description: Option<String>,
}

fn scalar_type(
    path: &Path,
    node: Node<'_, '_>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<ScalarType> {
    let is_integer = node.has_tag_name("IntegerParameterType");
    let encoding_name = if is_integer {
        "IntegerDataEncoding"
    } else {
        "FloatDataEncoding"
    };
    validate(
        path,
        node,
        &["name", "shortDescription", "signed"],
        &[encoding_name],
        diagnostics,
    );
    let mut encodings = node.children().filter(|child| child.is_element());
    let encoding = encodings.next();
    if let Some(extra) = encodings.next() {
        diagnostics.push(diagnostic(
            "multiple XTCE data encodings are unsupported",
            location(path, extra),
        ));
    }
    let mut size = 32;
    let mut unsigned = node.attribute("signed") == Some("false");
    if let Some(signed) = node.attribute("signed") {
        if !matches!(signed, "true" | "false") {
            diagnostics.push(diagnostic(
                "invalid XTCE signed value",
                location(path, node),
            ));
        }
    }
    if let Some(encoding) = encoding {
        if encoding.tag_name().name() != encoding_name {
            return None;
        }
        validate(
            path,
            encoding,
            &["sizeInBits", "encoding"],
            &[],
            diagnostics,
        );
        size = match encoding
            .attribute("sizeInBits")
            .unwrap_or("8")
            .parse::<usize>()
        {
            Ok(value) if value > 0 => value,
            _ => {
                diagnostics.push(diagnostic(
                    "invalid XTCE encoding sizeInBits",
                    location(path, encoding),
                ));
                return None;
            }
        };
        if let Some(value) = encoding.attribute("encoding") {
            if is_integer && value == "unsigned" {
                unsigned = true;
            } else if !(is_integer && value == "twosComplement"
                || !is_integer && value == "IEEE754_1985")
            {
                diagnostics.push(diagnostic(
                    format!("unsupported XTCE encoding '{value}'"),
                    location(path, encoding),
                ));
            }
        }
    }
    Some(ScalarType {
        size,
        data_type: if is_integer {
            if unsigned {
                DataType::Uint
            } else {
                DataType::Int
            }
        } else {
            DataType::Float
        },
        description: node.attribute("shortDescription").map(str::to_string),
    })
}

pub(super) fn parse(path: &Path, source: &str, target: &str) -> PacketParseResult {
    let mut result = PacketParseResult::default();
    let document = match Document::parse(source) {
        Ok(document) => document,
        Err(error) => {
            let position = error.pos();
            result.diagnostics.push(diagnostic(
                format!("invalid XTCE XML: {error}"),
                SourceLocation {
                    path: path.to_path_buf(),
                    line: position.row as usize,
                    column: position.col as usize,
                },
            ));
            return result;
        }
    };
    let root = document.root_element();
    if !root.has_tag_name("SpaceSystem") {
        result.diagnostics.push(diagnostic(
            "XTCE root must be SpaceSystem",
            location(path, root),
        ));
        return result;
    }
    validate(
        path,
        root,
        &["name"],
        &["TelemetryMetaData"],
        &mut result.diagnostics,
    );
    let Some(root_name) = required(path, root, "name", &mut result.diagnostics) else {
        return result;
    };
    let target = if target.is_empty() { root_name } else { target }.to_uppercase();
    let mut types = HashMap::new();
    let mut parameters = HashMap::new();
    let mut packet_names = HashMap::new();
    for metadata in root
        .children()
        .filter(|node| node.is_element() && node.has_tag_name("TelemetryMetaData"))
    {
        validate(
            path,
            metadata,
            &[],
            &["ParameterTypeSet", "ParameterSet", "ContainerSet"],
            &mut result.diagnostics,
        );
        for set in metadata.children().filter(Node::is_element) {
            match set.tag_name().name() {
                "ParameterTypeSet" => {
                    validate(
                        path,
                        set,
                        &[],
                        &["IntegerParameterType", "FloatParameterType"],
                        &mut result.diagnostics,
                    );
                    for node in set.children().filter(Node::is_element) {
                        if !matches!(
                            node.tag_name().name(),
                            "IntegerParameterType" | "FloatParameterType"
                        ) {
                            continue;
                        }
                        if let (Some(name), Some(value)) = (
                            required(path, node, "name", &mut result.diagnostics),
                            scalar_type(path, node, &mut result.diagnostics),
                        ) {
                            if types.insert(name, value).is_some() {
                                result.diagnostics.push(diagnostic(
                                    "duplicate XTCE parameter type",
                                    location(path, node),
                                ));
                            }
                        }
                    }
                }
                "ParameterSet" => {
                    validate(path, set, &[], &["Parameter"], &mut result.diagnostics);
                    for node in set
                        .children()
                        .filter(|node| node.is_element() && node.has_tag_name("Parameter"))
                    {
                        validate(
                            path,
                            node,
                            &["name", "parameterTypeRef"],
                            &[],
                            &mut result.diagnostics,
                        );
                        if let (Some(name), Some(reference)) = (
                            required(path, node, "name", &mut result.diagnostics),
                            required(path, node, "parameterTypeRef", &mut result.diagnostics),
                        ) {
                            if parameters.insert(name, reference).is_some() {
                                result.diagnostics.push(diagnostic(
                                    "duplicate XTCE parameter",
                                    location(path, node),
                                ));
                            }
                        }
                    }
                }
                "ContainerSet" => {
                    validate(
                        path,
                        set,
                        &[],
                        &["SequenceContainer"],
                        &mut result.diagnostics,
                    );
                    for node in set
                        .children()
                        .filter(|node| node.is_element() && node.has_tag_name("SequenceContainer"))
                    {
                        validate(
                            path,
                            node,
                            &["name", "shortDescription"],
                            &["EntryList"],
                            &mut result.diagnostics,
                        );
                        let Some(name) = required(path, node, "name", &mut result.diagnostics)
                        else {
                            continue;
                        };
                        let name = name.to_uppercase();
                        if packet_names.insert(name.clone(), ()).is_some() {
                            result
                                .diagnostics
                                .push(diagnostic("duplicate XTCE packet", location(path, node)));
                            continue;
                        }
                        let mut packet = PacketDefinition {
                            target: target.clone(),
                            name,
                            kind: PacketKind::Telemetry,
                            byte_order: ByteOrder::BigEndian,
                            description: node.attribute("shortDescription").map(str::to_string),
                            items: Vec::new(),
                            length_bits: 0,
                            location: location(path, node),
                            origin: ModelOrigin::Source,
                            source_statements: Vec::new(),
                            processors: Vec::new(),
                            allow_short: false,
                            disabled: false,
                            disable_messages: false,
                            hidden: false,
                            hazardous_description: None,
                            metadata: HashMap::new(),
                        };
                        for entries in node
                            .children()
                            .filter(|child| child.is_element() && child.has_tag_name("EntryList"))
                        {
                            validate(
                                path,
                                entries,
                                &[],
                                &["ParameterRefEntry"],
                                &mut result.diagnostics,
                            );
                            for entry in entries.children().filter(|child| {
                                child.is_element() && child.has_tag_name("ParameterRefEntry")
                            }) {
                                validate(
                                    path,
                                    entry,
                                    &["parameterRef"],
                                    &[],
                                    &mut result.diagnostics,
                                );
                                let Some(reference) =
                                    required(path, entry, "parameterRef", &mut result.diagnostics)
                                else {
                                    continue;
                                };
                                let Some(type_name) = parameters.get(reference) else {
                                    result.diagnostics.push(diagnostic(
                                        format!("XTCE parameterRef '{reference}' not found"),
                                        location(path, entry),
                                    ));
                                    continue;
                                };
                                let Some(item_type) = types.get(type_name) else {
                                    result.diagnostics.push(diagnostic(
                                        format!("XTCE parameterTypeRef '{type_name}' not found"),
                                        location(path, entry),
                                    ));
                                    continue;
                                };
                                let offset = match i64::try_from(packet.length_bits) {
                                    Ok(offset) => offset,
                                    Err(_) => {
                                        result.diagnostics.push(diagnostic(
                                            "XTCE item bit offset exceeds the supported range",
                                            location(path, entry),
                                        ));
                                        continue;
                                    }
                                };
                                let Some(length) = packet.length_bits.checked_add(item_type.size)
                                else {
                                    result.diagnostics.push(diagnostic(
                                        "XTCE packet length exceeds the supported range",
                                        location(path, entry),
                                    ));
                                    continue;
                                };
                                if packet
                                    .items
                                    .iter()
                                    .any(|item| item.name == reference.to_uppercase())
                                {
                                    result.diagnostics.push(diagnostic(
                                        "duplicate XTCE packet item",
                                        location(path, entry),
                                    ));
                                    continue;
                                }
                                packet.items.push(ItemDefinition {
                                    name: reference.to_uppercase(),
                                    id_value: None,
                                    bit_offset: offset,
                                    bit_size: item_type.size,
                                    data_type: item_type.data_type,
                                    kind: ItemKind::Item,
                                    array_size_bits: None,
                                    array_length: None,
                                    constraints: ValueConstraints::default(),
                                    description: item_type.description.clone(),
                                    location: location(path, entry),
                                    origin: ModelOrigin::Source,
                                    source_statements: Vec::new(),
                                    states: Vec::new(),
                                    limits: Vec::new(),
                                    limits_response: None,
                                    conversions: Vec::new(),
                                    generic_conversions: Vec::new(),
                                    metadata: HashMap::new(),
                                    units: None,
                                    format_string: None,
                                    required: false,
                                    overflow: None,
                                    overlap: false,
                                });
                                packet.length_bits = length;
                            }
                        }
                        result.packets.push(packet);
                    }
                }
                _ => {}
            }
        }
    }
    if !result.diagnostics.is_empty() {
        result.packets.clear();
    } else {
        result.packets.reverse();
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn basic_telemetry_matches_ruby_reference() {
        let result = parse(
            Path::new("reference.xtce"),
            include_str!("../../../phase0/xtce-basic.xtce"),
            "INST",
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        let packet = &result.packets[0];
        let snapshot = json!({
            "target": packet.target,
            "name": packet.name,
            "description": packet.description,
            "length_bits": packet.length_bits,
            "items": packet.items.iter().map(|item| json!({
                "name": item.name,
                "bit_offset": item.bit_offset,
                "bit_size": item.bit_size,
                "data_type": match item.data_type { DataType::Uint => "UINT", DataType::Int => "INT", DataType::Float => "FLOAT", _ => panic!("unexpected data type") },
                "description": item.description,
            })).collect::<Vec<_>>(),
        });
        let expected: serde_json::Value =
            serde_json::from_str(include_str!("../../../corpus/golden/xtce_basic.json")).unwrap();
        assert_eq!(snapshot, expected);
    }

    #[test]
    fn scalar_defaults_offsets_names_and_packet_order_match_ruby() {
        let source = r#"<SpaceSystem name="target"><TelemetryMetaData>
  <ParameterTypeSet>
    <IntegerParameterType name="U" signed="false"/>
    <IntegerParameterType name="I"><IntegerDataEncoding encoding="twosComplement"/></IntegerParameterType>
    <FloatParameterType name="F"><FloatDataEncoding sizeInBits="64"/></FloatParameterType>
  </ParameterTypeSet>
  <ParameterSet><Parameter name="one" parameterTypeRef="U"/><Parameter name="two" parameterTypeRef="I"/><Parameter name="third" parameterTypeRef="F"/></ParameterSet>
  <ContainerSet>
    <SequenceContainer name="status"><EntryList><ParameterRefEntry parameterRef="one"/><ParameterRefEntry parameterRef="two"/><ParameterRefEntry parameterRef="third"/></EntryList></SequenceContainer>
    <SequenceContainer name="second"/>
  </ContainerSet>
</TelemetryMetaData></SpaceSystem>"#;
        let result = parse(Path::new("types.xtce"), source, "INST");
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        assert_eq!(
            result
                .packets
                .iter()
                .map(|packet| packet.name.as_str())
                .collect::<Vec<_>>(),
            ["SECOND", "STATUS"]
        );
        let packet = &result.packets[1];
        assert_eq!(packet.target, "INST");
        assert_eq!(packet.length_bits, 104);
        assert_eq!(
            packet
                .items
                .iter()
                .map(|item| (
                    item.name.as_str(),
                    item.bit_offset,
                    item.bit_size,
                    item.data_type
                ))
                .collect::<Vec<_>>(),
            [
                ("ONE", 0, 32, DataType::Uint),
                ("TWO", 32, 8, DataType::Int),
                ("THIRD", 40, 64, DataType::Float)
            ]
        );
    }

    #[test]
    fn errors_report_xml_locations_and_do_not_return_partial_models() {
        let cases = [
            ("<SpaceSystem name=\"A\">\n <TelemetryMetaData>\n  <CommandMetaData/>\n </TelemetryMetaData>\n</SpaceSystem>", "unsupported XTCE element", 3, 3),
            ("<SpaceSystem name=\"A\">\n <TelemetryMetaData>\n  <ContainerSet><SequenceContainer name=\"B\"><EntryList>\n   <ParameterRefEntry parameterRef=\"MISSING\"/>\n  </EntryList></SequenceContainer></ContainerSet>\n </TelemetryMetaData>\n</SpaceSystem>", "parameterRef 'MISSING' not found", 4, 4),
            ("<SpaceSystem name=\"A\">\n <TelemetryMetaData>\n</SpaceSystem>", "invalid XTCE XML", 3, 1),
        ];
        for (source, message, line, column) in cases {
            let result = parse(Path::new("invalid.xtce"), source, "A");
            let error = result
                .diagnostics
                .iter()
                .find(|error| error.message.contains(message))
                .unwrap_or_else(|| panic!("{message}: {:?}", result.diagnostics));
            assert_eq!(error.location.path, Path::new("invalid.xtce"));
            assert_eq!(
                (error.location.line, error.location.column),
                (line, column),
                "{message}"
            );
            assert!(result.packets.is_empty());
        }
        let source = "<SpaceSystem name=\"é\"><Unknown/></SpaceSystem>";
        let result = parse(Path::new("unicode.xtce"), source, "");
        assert_eq!(
            result.diagnostics[0].location.column,
            source[..source.find("<Unknown").unwrap()].chars().count() + 1
        );
    }
}

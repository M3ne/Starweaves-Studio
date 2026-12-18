use crate::{
    diagnostic, parse_integer_literal, resolve_numeric_constraint, update_packet_length, ByteOrder,
    ConversionDefinition, DataType, ItemDefinition, ItemKind, LimitSetDefinition, ModelOrigin,
    PacketDefinition, PacketKind, PacketParseResult, StateDefinition, Units, ValueConstraints,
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
    byte_order: ByteOrder,
    description: Option<String>,
    initial_value: Option<String>,
    range: Option<(String, String, SourceLocation)>,
    conversion: Option<(Vec<f64>, SourceLocation)>,
    limits: Option<([f64; 4], SourceLocation)>,
    states: Vec<StateDefinition>,
    units: Option<Units>,
    location: SourceLocation,
}

fn byte_order_list(
    path: &Path,
    node: Node<'_, '_>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<ByteOrder> {
    validate(path, node, &[], &["Byte"], diagnostics);
    let mut bytes = Vec::new();
    for byte in node
        .children()
        .filter(|child| child.is_element() && child.has_tag_name("Byte"))
    {
        validate(path, byte, &["byteSignificance"], &[], diagnostics);
        let Some(value) = required(path, byte, "byteSignificance", diagnostics) else {
            continue;
        };
        match value.parse::<usize>() {
            Ok(value) => bytes.push(value),
            Err(_) => diagnostics.push(diagnostic(
                "invalid XTCE byte significance",
                location(path, byte),
            )),
        }
    }
    if bytes.is_empty() {
        diagnostics.push(diagnostic(
            "XTCE ByteOrderList requires Byte entries",
            location(path, node),
        ));
        return None;
    }
    let order = if bytes[0] == 0 {
        ByteOrder::LittleEndian
    } else {
        ByteOrder::BigEndian
    };
    let valid = match order {
        ByteOrder::LittleEndian => bytes
            .iter()
            .enumerate()
            .all(|(index, value)| *value == index),
        ByteOrder::BigEndian => bytes
            .iter()
            .rev()
            .enumerate()
            .all(|(index, value)| *value == index),
    };
    if !valid {
        diagnostics.push(diagnostic(
            "unsupported XTCE byte order",
            location(path, node),
        ));
        return None;
    }
    Some(order)
}

fn enum_states(
    path: &Path,
    node: Node<'_, '_>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Vec<StateDefinition> {
    let mut states: Vec<StateDefinition> = Vec::new();
    for list in node
        .children()
        .filter(|child| child.is_element() && child.has_tag_name("EnumerationList"))
    {
        validate(path, list, &[], &["Enumeration"], diagnostics);
        for entry in list
            .children()
            .filter(|child| child.is_element() && child.has_tag_name("Enumeration"))
        {
            validate(path, entry, &["label", "value"], &[], diagnostics);
            let (Some(name), Some(value)) = (
                required(path, entry, "label", diagnostics),
                required(path, entry, "value", diagnostics),
            ) else {
                continue;
            };
            let Some(number) = parse_integer_literal(value) else {
                diagnostics.push(diagnostic(
                    format!("invalid XTCE enumeration value '{value}'"),
                    location(path, entry),
                ));
                continue;
            };
            let state = StateDefinition {
                name: name.to_string(),
                value: number.to_string(),
                color: None,
                hazardous: false,
                description: None,
                location: location(path, entry),
            };
            if let Some(previous) = states.iter_mut().find(|state| state.name == name) {
                *previous = state;
            } else {
                states.push(state);
            }
        }
    }
    states
}

fn unit_set(path: &Path, node: Node<'_, '_>, diagnostics: &mut Vec<Diagnostic>) -> Option<Units> {
    let mut abbreviations = String::new();
    let mut names = String::new();
    let mut first_location = None;
    for set in node
        .children()
        .filter(|child| child.is_element() && child.has_tag_name("UnitSet"))
    {
        validate(path, set, &[], &["Unit"], diagnostics);
        for unit in set
            .children()
            .filter(|child| child.is_element() && child.has_tag_name("Unit"))
        {
            if unit
                .tag_name()
                .namespace()
                .is_some_and(|namespace| namespace != XTCE_NAMESPACE)
                || unit.attributes().any(|attribute| {
                    attribute.namespace().is_some()
                        || !matches!(attribute.name(), "description" | "power")
                })
                || unit.children().any(|child| child.is_element())
            {
                diagnostics.push(diagnostic(
                    "unsupported XTCE Unit content",
                    location(path, unit),
                ));
                continue;
            }
            let mut abbreviation = unit
                .children()
                .filter(|child| child.is_text())
                .filter_map(|child| child.text())
                .collect::<String>();
            let mut name = unit.attribute("description").unwrap_or("").to_string();
            if name.is_empty() {
                name.clone_from(&abbreviation);
            }
            if abbreviation.is_empty() {
                abbreviation.clone_from(&name);
            }
            if let Some(power) = unit.attribute("power") {
                abbreviation.push('^');
                abbreviation.push_str(power);
            }
            if !abbreviations.is_empty() {
                abbreviations.push('/');
            }
            abbreviations.push_str(&abbreviation);
            if !names.is_empty() {
                names.push('/');
            }
            names.push_str(&name);
            first_location.get_or_insert_with(|| location(path, set));
        }
    }
    first_location.map(|location| Units {
        name: names,
        abbreviation: abbreviations,
        location,
    })
}

fn polynomial(
    path: &Path,
    calibrator: Node<'_, '_>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<(Vec<f64>, SourceLocation)> {
    validate(
        path,
        calibrator,
        &[],
        &["PolynomialCalibrator"],
        diagnostics,
    );
    let mut polynomials = calibrator
        .children()
        .filter(|child| child.is_element() && child.has_tag_name("PolynomialCalibrator"));
    let Some(node) = polynomials.next() else {
        diagnostics.push(diagnostic(
            "XTCE DefaultCalibrator requires a PolynomialCalibrator",
            location(path, calibrator),
        ));
        return None;
    };
    if let Some(extra) = polynomials.next() {
        diagnostics.push(diagnostic(
            "multiple XTCE polynomial calibrators are unsupported",
            location(path, extra),
        ));
    }
    validate(path, node, &[], &["Term"], diagnostics);
    let mut coefficients = Vec::new();
    for term in node
        .children()
        .filter(|child| child.is_element() && child.has_tag_name("Term"))
    {
        validate(path, term, &["exponent", "coefficient"], &[], diagnostics);
        let (Some(exponent), Some(coefficient)) = (
            required(path, term, "exponent", diagnostics),
            required(path, term, "coefficient", diagnostics),
        ) else {
            continue;
        };
        let exponent = exponent.parse::<f64>().ok().filter(|value| {
            value.is_finite() && *value >= 0.0 && *value <= 4096.0 && value.fract() == 0.0
        });
        let coefficient = coefficient
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite());
        match (exponent, coefficient) {
            (Some(exponent), Some(coefficient)) => {
                let exponent = exponent as usize;
                if coefficients.len() <= exponent {
                    coefficients.resize(exponent + 1, 0.0);
                }
                coefficients[exponent] = coefficient;
            }
            _ => diagnostics.push(diagnostic(
                "invalid or unsupported XTCE polynomial term",
                location(path, term),
            )),
        }
    }
    if coefficients.is_empty() {
        diagnostics.push(diagnostic(
            "XTCE polynomial calibrator requires a term",
            location(path, node),
        ));
        return None;
    }
    Some((coefficients, location(path, node)))
}

fn alarm(
    path: &Path,
    node: Node<'_, '_>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<([f64; 4], SourceLocation)> {
    validate(path, node, &[], &["StaticAlarmRanges"], diagnostics);
    let mut ranges = node
        .children()
        .filter(|child| child.is_element() && child.has_tag_name("StaticAlarmRanges"));
    let Some(ranges_node) = ranges.next() else {
        diagnostics.push(diagnostic(
            "XTCE DefaultAlarm requires StaticAlarmRanges",
            location(path, node),
        ));
        return None;
    };
    if let Some(extra) = ranges.next() {
        diagnostics.push(diagnostic(
            "multiple XTCE alarm ranges are unsupported",
            location(path, extra),
        ));
    }
    validate(
        path,
        ranges_node,
        &[],
        &["WarningRange", "CriticalRange"],
        diagnostics,
    );
    let mut values = [0.0; 4];
    let mut has_range = false;
    for range in ranges_node.children().filter(Node::is_element) {
        let index = match range.tag_name().name() {
            "WarningRange" => 1,
            "CriticalRange" => 0,
            _ => continue,
        };
        has_range = true;
        validate(
            path,
            range,
            &["minInclusive", "maxInclusive"],
            &[],
            diagnostics,
        );
        for (attribute, index) in [("minInclusive", index), ("maxInclusive", 3 - index)] {
            if let Some(value) = range.attribute(attribute) {
                match value.parse::<f64>().ok().filter(|value| value.is_finite()) {
                    Some(value) => values[index] = value,
                    None => diagnostics.push(diagnostic(
                        format!("invalid XTCE alarm value '{value}'"),
                        location(path, range),
                    )),
                }
            }
        }
    }
    has_range.then(|| (values, location(path, ranges_node)))
}

fn scalar_type(
    path: &Path,
    node: Node<'_, '_>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<ScalarType> {
    let is_integer = matches!(
        node.tag_name().name(),
        "IntegerParameterType"
            | "IntegerArgumentType"
            | "EnumeratedParameterType"
            | "EnumeratedArgumentType"
    );
    let is_enumerated = matches!(
        node.tag_name().name(),
        "EnumeratedParameterType" | "EnumeratedArgumentType"
    );
    let is_string = matches!(
        node.tag_name().name(),
        "StringParameterType" | "StringArgumentType"
    );
    let is_block = matches!(
        node.tag_name().name(),
        "BinaryParameterType" | "BinaryArgumentType"
    );
    let encoding_name = if is_integer {
        "IntegerDataEncoding"
    } else if is_string {
        "StringDataEncoding"
    } else if is_block {
        "BinaryDataEncoding"
    } else {
        "FloatDataEncoding"
    };
    validate(
        path,
        node,
        &["name", "shortDescription", "signed", "initialValue"],
        &[
            encoding_name,
            "ValidRange",
            "DefaultCalibrator",
            "DefaultAlarm",
            "EnumerationList",
            "UnitSet",
            "ByteOrderList",
        ],
        diagnostics,
    );
    let mut encodings = node
        .children()
        .filter(|child| child.is_element() && child.has_tag_name(encoding_name));
    let encoding = encodings.next();
    if let Some(extra) = encodings.next() {
        diagnostics.push(diagnostic(
            "multiple XTCE data encodings are unsupported",
            location(path, extra),
        ));
    }
    let mut size = if is_string {
        0
    } else if is_enumerated || is_block {
        8
    } else {
        32
    };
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
        validate(
            path,
            encoding,
            &["sizeInBits", "encoding"],
            &["DefaultCalibrator", "SizeInBits", "ByteOrderList"],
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
            } else if if is_integer {
                value != "twosComplement"
            } else {
                is_string || is_block || value != "IEEE754_1985"
            } {
                diagnostics.push(diagnostic(
                    format!("unsupported XTCE encoding '{value}'"),
                    location(path, encoding),
                ));
            }
        }
        let mut sizes = encoding
            .children()
            .filter(|child| child.is_element() && child.has_tag_name("SizeInBits"));
        if let Some(size_node) = sizes.next() {
            validate(path, size_node, &[], &["Fixed", "FixedValue"], diagnostics);
            let mut fixed = size_node.children().filter(|child| child.is_element());
            if let Some(value) = fixed.next() {
                let parsed = if value.has_tag_name("Fixed") {
                    fixed_index(path, value, "fixed size", &[], diagnostics)
                } else if value.has_tag_name("FixedValue") {
                    fixed_index(path, size_node, "fixed size", &[], diagnostics)
                } else {
                    None
                };
                if let Some(parsed) = parsed {
                    match usize::try_from(parsed).ok().filter(|size| *size > 0) {
                        Some(value) => size = value,
                        None => diagnostics
                            .push(diagnostic("invalid XTCE fixed size", location(path, value))),
                    }
                }
            } else {
                diagnostics.push(diagnostic(
                    "XTCE SizeInBits requires a fixed value",
                    location(path, size_node),
                ));
            }
            if let Some(extra) = fixed.next() {
                diagnostics.push(diagnostic(
                    "multiple XTCE fixed sizes are unsupported",
                    location(path, extra),
                ));
            }
        }
        if let Some(extra) = sizes.next() {
            diagnostics.push(diagnostic(
                "multiple XTCE sizes are unsupported",
                location(path, extra),
            ));
        }
    }
    if size == 0 {
        diagnostics.push(diagnostic(
            "XTCE string type requires a fixed encoding size",
            location(path, node),
        ));
        return None;
    }
    let mut ranges = node
        .children()
        .filter(|child| child.is_element() && child.has_tag_name("ValidRange"));
    let range = ranges.next().and_then(|range| {
        validate(
            path,
            range,
            &["minInclusive", "maxInclusive"],
            &[],
            diagnostics,
        );
        let minimum = required(path, range, "minInclusive", diagnostics)?;
        let maximum = required(path, range, "maxInclusive", diagnostics)?;
        Some((
            minimum.to_string(),
            maximum.to_string(),
            location(path, range),
        ))
    });
    if let Some(extra) = ranges.next() {
        diagnostics.push(diagnostic(
            "multiple XTCE valid ranges are unsupported",
            location(path, extra),
        ));
    }
    let mut calibrators = node
        .children()
        .filter(|child| child.is_element() && child.has_tag_name("DefaultCalibrator"))
        .chain(encoding.into_iter().flat_map(|encoding| {
            encoding
                .children()
                .filter(|child| child.is_element() && child.has_tag_name("DefaultCalibrator"))
        }));
    let conversion = calibrators
        .next()
        .and_then(|calibrator| polynomial(path, calibrator, diagnostics));
    if let Some(extra) = calibrators.next() {
        diagnostics.push(diagnostic(
            "multiple XTCE default calibrators are unsupported",
            location(path, extra),
        ));
    }
    let mut alarms = node
        .children()
        .filter(|child| child.is_element() && child.has_tag_name("DefaultAlarm"));
    let limits = alarms
        .next()
        .and_then(|alarm_node| alarm(path, alarm_node, diagnostics));
    if let Some(extra) = alarms.next() {
        diagnostics.push(diagnostic(
            "multiple XTCE default alarms are unsupported",
            location(path, extra),
        ));
    }
    let mut byte_orders = node
        .children()
        .filter(|child| child.is_element() && child.has_tag_name("ByteOrderList"))
        .chain(encoding.into_iter().flat_map(|encoding| {
            encoding
                .children()
                .filter(|child| child.is_element() && child.has_tag_name("ByteOrderList"))
        }));
    let byte_order = match byte_orders.next() {
        Some(order) => byte_order_list(path, order, diagnostics)?,
        None => ByteOrder::BigEndian,
    };
    if let Some(extra) = byte_orders.next() {
        diagnostics.push(diagnostic(
            "multiple XTCE byte orders are unsupported",
            location(path, extra),
        ));
    }
    let states = enum_states(path, node, diagnostics);
    if !is_integer && !states.is_empty() {
        diagnostics.push(diagnostic(
            "XTCE enumeration requires an integer encoding",
            location(path, node),
        ));
    }
    let units = unit_set(path, node, diagnostics);
    Some(ScalarType {
        size,
        data_type: if is_integer {
            if unsigned {
                DataType::Uint
            } else {
                DataType::Int
            }
        } else if is_string {
            DataType::String
        } else if is_block {
            DataType::Block
        } else {
            DataType::Float
        },
        byte_order,
        description: node.attribute("shortDescription").map(str::to_string),
        initial_value: node.attribute("initialValue").map(str::to_string),
        range,
        conversion,
        limits,
        states,
        units,
        location: location(path, node),
    })
}

fn new_packet(
    path: &Path,
    node: Node<'_, '_>,
    target: &str,
    name: String,
    kind: PacketKind,
) -> PacketDefinition {
    PacketDefinition {
        target: target.to_string(),
        name,
        kind,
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
    }
}

fn finish_byte_order(packet: &mut PacketDefinition) {
    // Ruby's reserved big-endian telemetry items keep its packet default big-endian.
    if packet.kind != PacketKind::Command {
        return;
    }
    let mut orders = packet
        .items
        .iter()
        .filter(|item| !matches!(item.data_type, DataType::String | DataType::Block))
        .filter_map(|item| item.byte_order);
    if let Some(first) = orders.next() {
        if orders.all(|order| order == first) {
            packet.byte_order = first;
        }
    }
}

fn command_constraints(
    item_type: &ScalarType,
    is_array: bool,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<ValueConstraints> {
    if matches!(item_type.data_type, DataType::String | DataType::Block) {
        let (default, quoted) = if is_array {
            (None, false)
        } else {
            match item_type.initial_value.as_deref() {
                None => (Some(String::new()), true),
                Some(value) if value.starts_with("0x") || value.starts_with("0X") => {
                    let hex = &value[2..];
                    if hex.len() % 2 != 0 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                        diagnostics.push(diagnostic(
                            "invalid XTCE binary default",
                            item_type.location.clone(),
                        ));
                        return None;
                    }
                    (Some(value.to_string()), false)
                }
                Some(value)
                    if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') =>
                {
                    (Some(value[1..value.len() - 1].to_string()), true)
                }
                Some(_) => {
                    diagnostics.push(diagnostic(
                        "unsupported unquoted XTCE string default",
                        item_type.location.clone(),
                    ));
                    return None;
                }
            }
        };
        return Some(ValueConstraints {
            default_value_location: default.as_ref().map(|_| item_type.location.clone()),
            default_value: default,
            default_value_quoted: quoted,
            ..ValueConstraints::default()
        });
    }
    if let Err(message) = resolve_numeric_constraint("MAX", item_type.data_type, item_type.size) {
        diagnostics.push(diagnostic(
            format!("invalid XTCE command size: {message}"),
            item_type.location.clone(),
        ));
        return None;
    }
    let (minimum, maximum, range_location) = item_type.range.as_ref().map_or_else(
        || {
            (
                "MIN".to_string(),
                "MAX".to_string(),
                item_type.location.clone(),
            )
        },
        |(minimum, maximum, location)| (minimum.clone(), maximum.clone(), location.clone()),
    );
    let default = (!is_array).then(|| {
        item_type
            .initial_value
            .as_ref()
            .map(|value| {
                item_type
                    .states
                    .iter()
                    .find(|state| state.name == value.to_uppercase())
                    .map_or_else(|| value.clone(), |state| state.value.clone())
            })
            .unwrap_or_else(|| {
                if item_type.data_type == DataType::Float {
                    "0.0"
                } else {
                    "0"
                }
                .to_string()
            })
    });
    for (value, source) in [
        (default.as_deref(), &item_type.location),
        (
            item_type.range.as_ref().map(|range| range.0.as_str()),
            &range_location,
        ),
        (
            item_type.range.as_ref().map(|range| range.1.as_str()),
            &range_location,
        ),
    ] {
        if let Some(value) = value {
            let valid = match item_type.data_type {
                DataType::Int | DataType::Uint => parse_integer_literal(value).is_some(),
                DataType::Float => value.parse::<f64>().is_ok_and(f64::is_finite),
                _ => false,
            };
            if !valid {
                diagnostics.push(diagnostic(
                    format!("invalid XTCE numeric value '{value}'"),
                    source.clone(),
                ));
                return None;
            }
        }
    }
    for (value, source) in [
        (Some(minimum.as_str()), &range_location),
        (Some(maximum.as_str()), &range_location),
        (default.as_deref(), &item_type.location),
    ] {
        if let Some(Err(message)) = value
            .map(|value| resolve_numeric_constraint(value, item_type.data_type, item_type.size))
        {
            diagnostics.push(diagnostic(
                format!("invalid XTCE command constraint: {message}"),
                source.clone(),
            ));
            return None;
        }
    }
    Some(ValueConstraints {
        minimum: Some(minimum),
        minimum_location: Some(range_location.clone()),
        maximum: Some(maximum),
        maximum_location: Some(range_location),
        default_value_location: default.as_ref().map(|_| item_type.location.clone()),
        default_value: default,
        default_value_quoted: false,
    })
}

fn fixed_index(
    path: &Path,
    node: Node<'_, '_>,
    kind: &str,
    attributes: &[&str],
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<i64> {
    validate(path, node, attributes, &["FixedValue"], diagnostics);
    let mut values = node
        .children()
        .filter(|child| child.is_element() && child.has_tag_name("FixedValue"));
    let Some(value) = values.next() else {
        diagnostics.push(diagnostic(
            format!("XTCE {kind} requires FixedValue"),
            location(path, node),
        ));
        return None;
    };
    if let Some(extra) = values.next() {
        diagnostics.push(diagnostic(
            format!("multiple XTCE {kind} values are unsupported"),
            location(path, extra),
        ));
    }
    if value
        .tag_name()
        .namespace()
        .is_some_and(|namespace| namespace != XTCE_NAMESPACE)
        || value.attributes().len() != 0
        || value.children().any(|child| child.is_element())
    {
        diagnostics.push(diagnostic(
            "unsupported XTCE FixedValue content",
            location(path, value),
        ));
        return None;
    }
    match value.text().unwrap_or("").trim().parse::<i64>() {
        Ok(index) => Some(index),
        Err(_) => {
            diagnostics.push(diagnostic(
                format!("invalid XTCE {kind}"),
                location(path, value),
            ));
            None
        }
    }
}

fn array_count(
    path: &Path,
    entry: Node<'_, '_>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<usize> {
    let mut lists = entry
        .children()
        .filter(|child| child.is_element() && child.has_tag_name("DimensionList"));
    let Some(list) = lists.next() else {
        diagnostics.push(diagnostic(
            "XTCE array entry requires DimensionList",
            location(path, entry),
        ));
        return None;
    };
    if let Some(extra) = lists.next() {
        diagnostics.push(diagnostic(
            "multiple XTCE dimension lists are unsupported",
            location(path, extra),
        ));
    }
    validate(path, list, &[], &["Dimension"], diagnostics);
    let mut count = 1usize;
    let mut found = false;
    for dimension in list
        .children()
        .filter(|child| child.is_element() && child.has_tag_name("Dimension"))
    {
        found = true;
        validate(
            path,
            dimension,
            &[],
            &["StartingIndex", "EndingIndex"],
            diagnostics,
        );
        let mut starts = dimension
            .children()
            .filter(|child| child.is_element() && child.has_tag_name("StartingIndex"));
        let start = match starts.next() {
            Some(start) => fixed_index(path, start, "array index", &[], diagnostics)?,
            None => 0,
        };
        if let Some(extra) = starts.next() {
            diagnostics.push(diagnostic(
                "multiple XTCE starting indices are unsupported",
                location(path, extra),
            ));
        }
        let mut ends = dimension
            .children()
            .filter(|child| child.is_element() && child.has_tag_name("EndingIndex"));
        let Some(end) = ends.next() else {
            diagnostics.push(diagnostic(
                "XTCE dimension requires EndingIndex",
                location(path, dimension),
            ));
            return None;
        };
        let end = fixed_index(path, end, "array index", &[], diagnostics)?;
        if let Some(extra) = ends.next() {
            diagnostics.push(diagnostic(
                "multiple XTCE ending indices are unsupported",
                location(path, extra),
            ));
        }
        let length = (i128::from(end) - i128::from(start)).abs() + 1;
        count = match usize::try_from(length)
            .ok()
            .and_then(|length| count.checked_mul(length))
        {
            Some(count) => count,
            None => {
                diagnostics.push(diagnostic(
                    "XTCE array dimensions exceed the supported range",
                    location(path, dimension),
                ));
                return None;
            }
        };
    }
    if !found {
        diagnostics.push(diagnostic(
            "XTCE DimensionList requires a Dimension",
            location(path, list),
        ));
        return None;
    }
    Some(count)
}

fn entry_offset(
    path: &Path,
    entry: Node<'_, '_>,
    packet: &PacketDefinition,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<i64> {
    let mut locations = entry
        .children()
        .filter(|child| child.is_element() && child.has_tag_name("LocationInContainerInBits"));
    let Some(node) = locations.next() else {
        return match i64::try_from(packet.length_bits) {
            Ok(offset) => Some(offset),
            Err(_) => {
                diagnostics.push(diagnostic(
                    "XTCE item bit offset exceeds the supported range",
                    location(path, entry),
                ));
                None
            }
        };
    };
    if let Some(extra) = locations.next() {
        diagnostics.push(diagnostic(
            "multiple XTCE entry locations are unsupported",
            location(path, extra),
        ));
    }
    let value = fixed_index(
        path,
        node,
        "entry offset",
        &["referenceLocation"],
        diagnostics,
    )?;
    let offset = match node.attribute("referenceLocation") {
        Some("containerStart") => Some(value),
        Some("containerEnd") => value.checked_neg(),
        Some("previousEntry") | None => i64::try_from(packet.length_bits.div_ceil(8))
            .ok()
            .and_then(|length| length.checked_add(value)),
        Some(reference) => {
            diagnostics.push(diagnostic(
                format!("unsupported XTCE referenceLocation '{reference}'"),
                location(path, node),
            ));
            return None;
        }
    };
    if offset.is_none() {
        diagnostics.push(diagnostic(
            "XTCE item bit offset exceeds the supported range",
            location(path, node),
        ));
    }
    offset
}

fn append_scalar(
    path: &Path,
    entry: Node<'_, '_>,
    packet: &mut PacketDefinition,
    reference: &str,
    item_type: &ScalarType,
    array_count: Option<usize>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let Some(offset) = entry_offset(path, entry, packet, diagnostics) else {
        return;
    };
    let Some(total_bits) = item_type.size.checked_mul(array_count.unwrap_or(1)) else {
        diagnostics.push(diagnostic(
            "XTCE array size exceeds the supported range",
            location(path, entry),
        ));
        return;
    };
    let array_size = if array_count.is_some() {
        match (
            i64::try_from(total_bits),
            array_count.and_then(|count| i64::try_from(count).ok()),
        ) {
            (Ok(bits), Some(count)) => Some((bits, count)),
            _ => {
                diagnostics.push(diagnostic(
                    "XTCE array size exceeds the supported range",
                    location(path, entry),
                ));
                return;
            }
        }
    } else {
        None
    };
    if packet
        .items
        .iter()
        .any(|item| item.name == reference.to_uppercase())
    {
        diagnostics.push(diagnostic(
            "duplicate XTCE packet item",
            location(path, entry),
        ));
        return;
    }
    let constraints = if packet.kind == PacketKind::Command {
        let Some(constraints) = command_constraints(item_type, array_size.is_some(), diagnostics)
        else {
            return;
        };
        constraints
    } else {
        ValueConstraints::default()
    };
    let conversions = item_type
        .conversion
        .as_ref()
        .map(|(coefficients, location)| {
            if packet.kind == PacketKind::Command {
                ConversionDefinition::PolynomialWrite {
                    coefficients: coefficients.clone(),
                    location: location.clone(),
                }
            } else {
                ConversionDefinition::PolynomialRead {
                    coefficients: coefficients.clone(),
                    location: location.clone(),
                }
            }
        })
        .into_iter()
        .collect();
    let limits = if packet.kind == PacketKind::Telemetry {
        item_type
            .limits
            .as_ref()
            .map(|(values, location)| LimitSetDefinition {
                name: "DEFAULT".to_string(),
                persistence: "1".to_string(),
                enabled: "ENABLED".to_string(),
                thresholds: values.iter().map(f64::to_string).collect(),
                location: location.clone(),
            })
            .into_iter()
            .collect()
    } else {
        Vec::new()
    };
    packet.items.push(ItemDefinition {
        name: reference.to_uppercase(),
        id_value: None,
        bit_offset: offset,
        bit_size: item_type.size,
        data_type: item_type.data_type,
        byte_order: Some(item_type.byte_order),
        kind: match (packet.kind, array_size.is_some()) {
            (PacketKind::Command, false) => ItemKind::Parameter,
            (PacketKind::Command, true) => ItemKind::ArrayParameter,
            (PacketKind::Telemetry, false) => ItemKind::Item,
            (PacketKind::Telemetry, true) => ItemKind::ArrayItem,
        },
        array_size_bits: array_size.map(|size| size.0),
        array_length: array_size.map(|size| size.1),
        constraints,
        description: item_type.description.clone(),
        location: location(path, entry),
        origin: ModelOrigin::Source,
        source_statements: Vec::new(),
        states: item_type.states.clone(),
        limits,
        limits_response: None,
        conversions,
        generic_conversions: Vec::new(),
        metadata: HashMap::new(),
        units: item_type.units.clone(),
        format_string: None,
        required: false,
        overflow: None,
        overlap: false,
    });
    if update_packet_length(packet).is_none() {
        packet.items.pop();
        diagnostics.push(diagnostic(
            "XTCE packet length exceeds the supported range",
            location(path, entry),
        ));
    }
}

fn inherit_command_items(
    path: &Path,
    node: Node<'_, '_>,
    packet: &mut PacketDefinition,
    base: &PacketDefinition,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for item in &base.items {
        if !packet
            .items
            .iter()
            .any(|existing| existing.name == item.name)
        {
            packet.items.push(item.clone());
        }
    }
    if update_packet_length(packet).is_none() {
        diagnostics.push(diagnostic(
            "inherited XTCE command length exceeds the supported range",
            location(path, node),
        ));
    }
}

fn apply_restrictions(
    path: &Path,
    base: Node<'_, '_>,
    packet: &mut PacketDefinition,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for criteria in base
        .children()
        .filter(|child| child.is_element() && child.has_tag_name("RestrictionCriteria"))
    {
        validate(
            path,
            criteria,
            &[],
            &["Comparison", "ComparisonList"],
            diagnostics,
        );
        for child in criteria.children().filter(Node::is_element) {
            if child.has_tag_name("ComparisonList") {
                validate(path, child, &[], &["Comparison"], diagnostics);
            }
            let comparisons = std::iter::once(child)
                .filter(|child| child.has_tag_name("Comparison"))
                .chain(child.children().filter(|comparison| {
                    child.has_tag_name("ComparisonList")
                        && comparison.is_element()
                        && comparison.has_tag_name("Comparison")
                }));
            for comparison in comparisons {
                validate(
                    path,
                    comparison,
                    &["parameterRef", "value", "comparisonOperator"],
                    &[],
                    diagnostics,
                );
                if let Some(operator) = comparison.attribute("comparisonOperator") {
                    if operator != "==" {
                        diagnostics.push(diagnostic(
                            format!("unsupported XTCE comparison operator '{operator}'"),
                            location(path, comparison),
                        ));
                        continue;
                    }
                }
                let (Some(name), Some(value)) = (
                    required(path, comparison, "parameterRef", diagnostics),
                    required(path, comparison, "value", diagnostics),
                ) else {
                    continue;
                };
                let Some(item) = packet
                    .items
                    .iter_mut()
                    .find(|item| item.name == name.to_uppercase())
                else {
                    diagnostics.push(diagnostic(
                        format!("XTCE restriction item '{name}' not found"),
                        location(path, comparison),
                    ));
                    continue;
                };
                let Some(integer) = parse_integer_literal(value) else {
                    diagnostics.push(diagnostic(
                        "invalid XTCE restriction value",
                        location(path, comparison),
                    ));
                    continue;
                };
                let value = integer.to_string();
                if !matches!(item.data_type, DataType::Int | DataType::Uint)
                    || item.array_size_bits.is_some()
                    || resolve_numeric_constraint(&value, item.data_type, item.bit_size).is_err()
                {
                    diagnostics.push(diagnostic(
                        "unsupported XTCE restriction value",
                        location(path, comparison),
                    ));
                    continue;
                }
                item.id_value = Some(value.clone());
                if packet.kind == PacketKind::Command {
                    item.constraints.default_value = Some(value);
                    item.constraints.default_value_location = Some(location(path, comparison));
                    item.constraints.default_value_quoted = false;
                }
            }
        }
    }
}

fn assign_inherited_arguments(
    path: &Path,
    base: Node<'_, '_>,
    packet: &mut PacketDefinition,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for list in base
        .children()
        .filter(|child| child.is_element() && child.has_tag_name("ArgumentAssignmentList"))
    {
        validate(path, list, &[], &["ArgumentAssignment"], diagnostics);
        for assignment in list
            .children()
            .filter(|child| child.is_element() && child.has_tag_name("ArgumentAssignment"))
        {
            validate(
                path,
                assignment,
                &["argumentName", "argumentValue"],
                &[],
                diagnostics,
            );
            let (Some(name), Some(value)) = (
                required(path, assignment, "argumentName", diagnostics),
                required(path, assignment, "argumentValue", diagnostics),
            ) else {
                continue;
            };
            let Some(item) = packet
                .items
                .iter_mut()
                .find(|item| item.name == name.to_uppercase())
            else {
                diagnostics.push(diagnostic(
                    format!("XTCE assigned argument '{name}' not found"),
                    location(path, assignment),
                ));
                continue;
            };
            let integer = item
                .states
                .iter()
                .find(|state| state.name == value.to_uppercase())
                .and_then(|state| parse_integer_literal(&state.value))
                .or_else(|| parse_integer_literal(value));
            let Some(integer) = integer else {
                diagnostics.push(diagnostic(
                    "invalid XTCE argument assignment",
                    location(path, assignment),
                ));
                continue;
            };
            if !matches!(item.data_type, DataType::Int | DataType::Uint)
                || item.array_size_bits.is_some()
                || resolve_numeric_constraint(&integer.to_string(), item.data_type, item.bit_size)
                    .is_err()
            {
                diagnostics.push(diagnostic(
                    "unsupported XTCE argument assignment",
                    location(path, assignment),
                ));
                continue;
            }
            let value = integer.to_string();
            item.id_value = Some(value.clone());
            item.constraints.default_value = Some(value);
            item.constraints.default_value_location = Some(location(path, assignment));
            item.constraints.default_value_quoted = false;
        }
    }
}

fn parse_commands(path: &Path, root: Node<'_, '_>, target: &str, result: &mut PacketParseResult) {
    let mut types = HashMap::new();
    let mut array_types = HashMap::new();
    let mut arguments = HashMap::new();
    let mut commands: HashMap<String, PacketDefinition> = HashMap::new();
    let mut containers: HashMap<&str, PacketDefinition> = HashMap::new();
    for metadata in root
        .children()
        .filter(|node| node.is_element() && node.has_tag_name("CommandMetaData"))
    {
        validate(
            path,
            metadata,
            &[],
            &["ArgumentTypeSet", "MetaCommandSet"],
            &mut result.diagnostics,
        );
        for set in metadata.children().filter(Node::is_element) {
            match set.tag_name().name() {
                "ArgumentTypeSet" => {
                    validate(
                        path,
                        set,
                        &[],
                        &[
                            "IntegerArgumentType",
                            "FloatArgumentType",
                            "EnumeratedArgumentType",
                            "StringArgumentType",
                            "BinaryArgumentType",
                            "ArrayArgumentType",
                        ],
                        &mut result.diagnostics,
                    );
                    for node in set.children().filter(Node::is_element) {
                        if node.has_tag_name("ArrayArgumentType") {
                            validate(
                                path,
                                node,
                                &["name", "arrayTypeRef"],
                                &[],
                                &mut result.diagnostics,
                            );
                            if let (Some(name), Some(reference)) = (
                                required(path, node, "name", &mut result.diagnostics),
                                required(path, node, "arrayTypeRef", &mut result.diagnostics),
                            ) {
                                if types.contains_key(name)
                                    || array_types.insert(name, reference).is_some()
                                {
                                    result.diagnostics.push(diagnostic(
                                        "duplicate XTCE argument type",
                                        location(path, node),
                                    ));
                                }
                            }
                            continue;
                        }
                        if !matches!(
                            node.tag_name().name(),
                            "IntegerArgumentType"
                                | "FloatArgumentType"
                                | "EnumeratedArgumentType"
                                | "StringArgumentType"
                                | "BinaryArgumentType"
                        ) {
                            continue;
                        }
                        if let (Some(name), Some(value)) = (
                            required(path, node, "name", &mut result.diagnostics),
                            scalar_type(path, node, &mut result.diagnostics),
                        ) {
                            if array_types.contains_key(name) || types.insert(name, value).is_some()
                            {
                                result.diagnostics.push(diagnostic(
                                    "duplicate XTCE argument type",
                                    location(path, node),
                                ));
                            }
                        }
                    }
                }
                "MetaCommandSet" => {
                    validate(path, set, &[], &["MetaCommand"], &mut result.diagnostics);
                    for node in set
                        .children()
                        .filter(|node| node.is_element() && node.has_tag_name("MetaCommand"))
                    {
                        validate(
                            path,
                            node,
                            &["name", "shortDescription", "abstract"],
                            &["BaseMetaCommand", "ArgumentList", "CommandContainer"],
                            &mut result.diagnostics,
                        );
                        let Some(name) = required(path, node, "name", &mut result.diagnostics)
                        else {
                            continue;
                        };
                        let name = name.to_uppercase();
                        if commands.contains_key(&name) {
                            result
                                .diagnostics
                                .push(diagnostic("duplicate XTCE command", location(path, node)));
                            continue;
                        }
                        let mut packet = new_packet(path, node, target, name, PacketKind::Command);
                        let mut container_names = Vec::new();
                        let is_abstract = match node.attribute("abstract") {
                            None => false,
                            Some(value) if value.eq_ignore_ascii_case("true") => true,
                            Some(value) if value.eq_ignore_ascii_case("false") => false,
                            Some(_) => {
                                result.diagnostics.push(diagnostic(
                                    "invalid XTCE abstract value",
                                    location(path, node),
                                ));
                                continue;
                            }
                        };
                        let mut bases = node.children().filter(|child| {
                            child.is_element() && child.has_tag_name("BaseMetaCommand")
                        });
                        if let Some(base) = bases.next() {
                            validate(
                                path,
                                base,
                                &["metaCommandRef"],
                                &["ArgumentAssignmentList"],
                                &mut result.diagnostics,
                            );
                            if let Some(reference) =
                                required(path, base, "metaCommandRef", &mut result.diagnostics)
                            {
                                if let Some(parent) = commands.get(&reference.to_uppercase()) {
                                    inherit_command_items(
                                        path,
                                        base,
                                        &mut packet,
                                        parent,
                                        &mut result.diagnostics,
                                    );
                                } else {
                                    result.diagnostics.push(diagnostic(
                                        format!("XTCE BaseMetaCommand '{reference}' not found"),
                                        location(path, base),
                                    ));
                                }
                            }
                        }
                        if let Some(extra) = bases.next() {
                            result.diagnostics.push(diagnostic(
                                "multiple XTCE base commands are unsupported",
                                location(path, extra),
                            ));
                        }
                        for child in node.children().filter(Node::is_element) {
                            match child.tag_name().name() {
                                "BaseMetaCommand" => {
                                    assign_inherited_arguments(
                                        path,
                                        child,
                                        &mut packet,
                                        &mut result.diagnostics,
                                    );
                                }
                                "ArgumentList" => {
                                    validate(
                                        path,
                                        child,
                                        &[],
                                        &["Argument"],
                                        &mut result.diagnostics,
                                    );
                                    for argument in child.children().filter(|child| {
                                        child.is_element() && child.has_tag_name("Argument")
                                    }) {
                                        validate(
                                            path,
                                            argument,
                                            &["name", "argumentTypeRef"],
                                            &[],
                                            &mut result.diagnostics,
                                        );
                                        if let (Some(name), Some(reference)) = (
                                            required(
                                                path,
                                                argument,
                                                "name",
                                                &mut result.diagnostics,
                                            ),
                                            required(
                                                path,
                                                argument,
                                                "argumentTypeRef",
                                                &mut result.diagnostics,
                                            ),
                                        ) {
                                            arguments.insert(name, reference);
                                        }
                                    }
                                }
                                "CommandContainer" => {
                                    validate(
                                        path,
                                        child,
                                        &["name"],
                                        &["BaseContainer", "EntryList"],
                                        &mut result.diagnostics,
                                    );
                                    let mut bases = child.children().filter(|node| {
                                        node.is_element() && node.has_tag_name("BaseContainer")
                                    });
                                    if let Some(base) = bases.next() {
                                        validate(
                                            path,
                                            base,
                                            &["containerRef"],
                                            &["RestrictionCriteria"],
                                            &mut result.diagnostics,
                                        );
                                        if let Some(reference) = required(
                                            path,
                                            base,
                                            "containerRef",
                                            &mut result.diagnostics,
                                        ) {
                                            if let Some(parent) = containers.get(reference) {
                                                inherit_command_items(
                                                    path,
                                                    base,
                                                    &mut packet,
                                                    parent,
                                                    &mut result.diagnostics,
                                                );
                                            } else {
                                                result.diagnostics.push(diagnostic(format!("XTCE BaseContainer '{reference}' not found"), location(path, base)));
                                            }
                                        }
                                        apply_restrictions(
                                            path,
                                            base,
                                            &mut packet,
                                            &mut result.diagnostics,
                                        );
                                    }
                                    if let Some(extra) = bases.next() {
                                        result.diagnostics.push(diagnostic(
                                            "multiple XTCE base containers are unsupported",
                                            location(path, extra),
                                        ));
                                    }
                                    for entries in child.children().filter(|child| {
                                        child.is_element() && child.has_tag_name("EntryList")
                                    }) {
                                        validate(
                                            path,
                                            entries,
                                            &[],
                                            &["ArgumentRefEntry", "ArrayArgumentRefEntry"],
                                            &mut result.diagnostics,
                                        );
                                        for entry in entries.children().filter(|child| {
                                            child.is_element()
                                                && matches!(
                                                    child.tag_name().name(),
                                                    "ArgumentRefEntry" | "ArrayArgumentRefEntry"
                                                )
                                        }) {
                                            let is_array =
                                                entry.has_tag_name("ArrayArgumentRefEntry");
                                            let attribute = if is_array {
                                                "parameterRef"
                                            } else {
                                                "argumentRef"
                                            };
                                            validate(
                                                path,
                                                entry,
                                                &[attribute],
                                                if is_array {
                                                    &["DimensionList", "LocationInContainerInBits"]
                                                } else {
                                                    &["LocationInContainerInBits"]
                                                },
                                                &mut result.diagnostics,
                                            );
                                            let Some(reference) = required(
                                                path,
                                                entry,
                                                attribute,
                                                &mut result.diagnostics,
                                            ) else {
                                                continue;
                                            };
                                            let Some(type_name) = arguments.get(reference) else {
                                                result.diagnostics.push(diagnostic(
                                                    format!(
                                                        "XTCE {attribute} '{reference}' not found"
                                                    ),
                                                    location(path, entry),
                                                ));
                                                continue;
                                            };
                                            let scalar_name = if is_array {
                                                let Some(scalar_name) = array_types.get(type_name)
                                                else {
                                                    result.diagnostics.push(diagnostic(format!("XTCE array argument type '{type_name}' not found"), location(path, entry)));
                                                    continue;
                                                };
                                                *scalar_name
                                            } else {
                                                *type_name
                                            };
                                            let Some(item_type) = types.get(scalar_name) else {
                                                let reference_kind = if is_array {
                                                    "arrayTypeRef"
                                                } else {
                                                    "argumentTypeRef"
                                                };
                                                result.diagnostics.push(diagnostic(format!("XTCE {reference_kind} '{scalar_name}' not found"), location(path, entry)));
                                                continue;
                                            };
                                            let count = if is_array {
                                                let Some(count) = array_count(
                                                    path,
                                                    entry,
                                                    &mut result.diagnostics,
                                                ) else {
                                                    continue;
                                                };
                                                Some(count)
                                            } else {
                                                None
                                            };
                                            append_scalar(
                                                path,
                                                entry,
                                                &mut packet,
                                                reference,
                                                item_type,
                                                count,
                                                &mut result.diagnostics,
                                            );
                                        }
                                    }
                                    if let Some(name) = child.attribute("name") {
                                        containers.insert(name, packet.clone());
                                        container_names.push(name);
                                    }
                                }
                                _ => {}
                            }
                        }
                        finish_byte_order(&mut packet);
                        for name in container_names {
                            containers.insert(name, packet.clone());
                        }
                        commands.insert(packet.name.clone(), packet.clone());
                        if !is_abstract {
                            result.packets.push(packet);
                        }
                    }
                }
                _ => {}
            }
        }
    }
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
        &["TelemetryMetaData", "CommandMetaData"],
        &mut result.diagnostics,
    );
    let Some(root_name) = required(path, root, "name", &mut result.diagnostics) else {
        return result;
    };
    let target = if target.is_empty() { root_name } else { target }.to_uppercase();
    let mut types = HashMap::new();
    let mut array_types = HashMap::new();
    let mut parameters = HashMap::new();
    let mut packet_names = HashMap::new();
    let mut containers: HashMap<&str, PacketDefinition> = HashMap::new();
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
                        &[
                            "IntegerParameterType",
                            "FloatParameterType",
                            "EnumeratedParameterType",
                            "StringParameterType",
                            "BinaryParameterType",
                            "ArrayParameterType",
                        ],
                        &mut result.diagnostics,
                    );
                    for node in set.children().filter(Node::is_element) {
                        if node.has_tag_name("ArrayParameterType") {
                            validate(
                                path,
                                node,
                                &["name", "arrayTypeRef"],
                                &[],
                                &mut result.diagnostics,
                            );
                            if let (Some(name), Some(reference)) = (
                                required(path, node, "name", &mut result.diagnostics),
                                required(path, node, "arrayTypeRef", &mut result.diagnostics),
                            ) {
                                if types.contains_key(name)
                                    || array_types.insert(name, reference).is_some()
                                {
                                    result.diagnostics.push(diagnostic(
                                        "duplicate XTCE parameter type",
                                        location(path, node),
                                    ));
                                }
                            }
                            continue;
                        }
                        if !matches!(
                            node.tag_name().name(),
                            "IntegerParameterType"
                                | "FloatParameterType"
                                | "EnumeratedParameterType"
                                | "StringParameterType"
                                | "BinaryParameterType"
                        ) {
                            continue;
                        }
                        if let (Some(name), Some(value)) = (
                            required(path, node, "name", &mut result.diagnostics),
                            scalar_type(path, node, &mut result.diagnostics),
                        ) {
                            if array_types.contains_key(name) || types.insert(name, value).is_some()
                            {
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
                            &["name", "shortDescription", "abstract"],
                            &["BaseContainer", "EntryList"],
                            &mut result.diagnostics,
                        );
                        let Some(name) = required(path, node, "name", &mut result.diagnostics)
                        else {
                            continue;
                        };
                        let source_name = name;
                        let name = source_name.to_uppercase();
                        if packet_names.insert(name.clone(), ()).is_some() {
                            result
                                .diagnostics
                                .push(diagnostic("duplicate XTCE packet", location(path, node)));
                            continue;
                        }
                        let mut packet =
                            new_packet(path, node, &target, name, PacketKind::Telemetry);
                        let is_abstract = match node.attribute("abstract") {
                            None => false,
                            Some(value) if value.eq_ignore_ascii_case("true") => true,
                            Some(value) if value.eq_ignore_ascii_case("false") => false,
                            Some(_) => {
                                result.diagnostics.push(diagnostic(
                                    "invalid XTCE abstract value",
                                    location(path, node),
                                ));
                                continue;
                            }
                        };
                        let mut bases = node.children().filter(|child| {
                            child.is_element() && child.has_tag_name("BaseContainer")
                        });
                        if let Some(base) = bases.next() {
                            validate(
                                path,
                                base,
                                &["containerRef"],
                                &["RestrictionCriteria"],
                                &mut result.diagnostics,
                            );
                            if let Some(reference) =
                                required(path, base, "containerRef", &mut result.diagnostics)
                            {
                                if let Some(parent) = containers.get(reference) {
                                    packet.items = parent.items.clone();
                                    packet.length_bits = parent.length_bits;
                                } else {
                                    result.diagnostics.push(diagnostic(
                                        format!("XTCE BaseContainer '{reference}' not found"),
                                        location(path, base),
                                    ));
                                }
                            }
                            apply_restrictions(path, base, &mut packet, &mut result.diagnostics);
                        }
                        if let Some(extra) = bases.next() {
                            result.diagnostics.push(diagnostic(
                                "multiple XTCE base containers are unsupported",
                                location(path, extra),
                            ));
                        }
                        for entries in node
                            .children()
                            .filter(|child| child.is_element() && child.has_tag_name("EntryList"))
                        {
                            validate(
                                path,
                                entries,
                                &[],
                                &["ParameterRefEntry", "ArrayParameterRefEntry"],
                                &mut result.diagnostics,
                            );
                            for entry in entries.children().filter(|child| {
                                child.is_element()
                                    && matches!(
                                        child.tag_name().name(),
                                        "ParameterRefEntry" | "ArrayParameterRefEntry"
                                    )
                            }) {
                                let is_array = entry.has_tag_name("ArrayParameterRefEntry");
                                validate(
                                    path,
                                    entry,
                                    &["parameterRef"],
                                    if is_array {
                                        &["DimensionList", "LocationInContainerInBits"]
                                    } else {
                                        &["LocationInContainerInBits"]
                                    },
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
                                let scalar_name = if is_array {
                                    let Some(scalar_name) = array_types.get(type_name) else {
                                        result.diagnostics.push(diagnostic(
                                            format!(
                                                "XTCE array parameter type '{type_name}' not found"
                                            ),
                                            location(path, entry),
                                        ));
                                        continue;
                                    };
                                    *scalar_name
                                } else {
                                    *type_name
                                };
                                let Some(item_type) = types.get(scalar_name) else {
                                    let reference_kind = if is_array {
                                        "arrayTypeRef"
                                    } else {
                                        "parameterTypeRef"
                                    };
                                    result.diagnostics.push(diagnostic(
                                        format!("XTCE {reference_kind} '{scalar_name}' not found"),
                                        location(path, entry),
                                    ));
                                    continue;
                                };
                                let count = if is_array {
                                    let Some(count) =
                                        array_count(path, entry, &mut result.diagnostics)
                                    else {
                                        continue;
                                    };
                                    Some(count)
                                } else {
                                    None
                                };
                                append_scalar(
                                    path,
                                    entry,
                                    &mut packet,
                                    reference,
                                    item_type,
                                    count,
                                    &mut result.diagnostics,
                                );
                            }
                        }
                        containers.insert(source_name, packet.clone());
                        if !is_abstract {
                            result.packets.push(packet);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    parse_commands(path, root, &target, &mut result);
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
    use crate::NumericConstraint;
    use serde_json::json;

    fn numeric(value: &str, item: &ItemDefinition) -> serde_json::Value {
        match resolve_numeric_constraint(value, item.data_type, item.bit_size).unwrap() {
            NumericConstraint::Integer(value) => json!(value),
            NumericConstraint::Float(value) => json!(value),
        }
    }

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
    fn scalar_commands_match_ruby_reference() {
        let result = parse(
            Path::new("command.xtce"),
            include_str!("../../../phase0/xtce-command.xtce"),
            "INST",
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        assert_eq!(result.packets.len(), 1);
        let packet = &result.packets[0];
        assert_eq!(packet.kind, PacketKind::Command);
        assert_eq!((packet.location.line, packet.location.column), (17, 7));
        let item = &packet.items[0];
        assert_eq!((item.location.line, item.location.column), (25, 13));
        assert_eq!(item.constraints.minimum_location.as_ref().unwrap().line, 7);
        assert_eq!(
            item.constraints
                .default_value_location
                .as_ref()
                .unwrap()
                .line,
            5
        );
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
                "minimum": numeric(item.constraints.minimum.as_deref().unwrap(), item),
                "maximum": numeric(item.constraints.maximum.as_deref().unwrap(), item),
                "default": numeric(item.constraints.default_value.as_deref().unwrap(), item),
            })).collect::<Vec<_>>(),
        });
        let expected: serde_json::Value =
            serde_json::from_str(include_str!("../../../corpus/golden/xtce_command.json")).unwrap();
        assert_eq!(snapshot, expected);
    }

    #[test]
    fn polynomial_and_alarm_limits_match_ruby_reference() {
        let result = parse(
            Path::new("calibration.xtce"),
            include_str!("../../../phase0/xtce-calibration.xtce"),
            "INST",
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        let telemetry = result
            .packets
            .iter()
            .find(|packet| packet.kind == PacketKind::Telemetry)
            .unwrap();
        let command = result
            .packets
            .iter()
            .find(|packet| packet.kind == PacketKind::Command)
            .unwrap();
        let item = &telemetry.items[0];
        let ConversionDefinition::PolynomialRead {
            coefficients: read,
            location: read_location,
        } = &item.conversions[0]
        else {
            panic!("expected read conversion")
        };
        assert_eq!((read_location.line, read_location.column), (8, 13));
        let limits = &item.limits[0];
        assert_eq!((limits.location.line, limits.location.column), (15, 11));
        let ConversionDefinition::PolynomialWrite {
            coefficients: write,
            ..
        } = &command.items[0].conversions[0]
        else {
            panic!("expected write conversion")
        };
        let snapshot = json!({
            "telemetry": {
                "coefficients": read,
                "limits": limits.thresholds.iter().map(|value| value.parse::<f64>().unwrap()).collect::<Vec<_>>(),
                "enabled": limits.enabled == "ENABLED",
                "persistence": limits.persistence.parse::<u64>().unwrap()
            },
            "command": {"coefficients": write}
        });
        let expected: serde_json::Value =
            serde_json::from_str(include_str!("../../../corpus/golden/xtce_calibration.json"))
                .unwrap();
        assert_eq!(snapshot, expected);
    }

    #[test]
    fn telemetry_arrays_and_base_containers_match_ruby_reference() {
        let result = parse(
            Path::new("array.xtce"),
            include_str!("../../../phase0/xtce-array.xtce"),
            "INST",
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        assert_eq!(result.packets.len(), 1);
        let packet = &result.packets[0];
        assert_eq!(packet.items[0].location.line, 16);
        assert_eq!(packet.items[1].location.line, 21);
        assert_eq!(packet.items[1].kind, ItemKind::ArrayItem);
        assert_eq!(packet.items[1].array_length, Some(6));
        let snapshot = json!({
            "packets": result.packets.iter().map(|packet| &packet.name).collect::<Vec<_>>(),
            "length_bits": packet.length_bits,
            "items": packet.items.iter().map(|item| json!({
                "name": item.name,
                "bit_offset": item.bit_offset,
                "bit_size": item.bit_size,
                "data_type": match item.data_type { DataType::Uint => "UINT", DataType::Int => "INT", DataType::Float => "FLOAT", _ => panic!("unexpected data type") },
                "array_size": item.array_size_bits,
            })).collect::<Vec<_>>()
        });
        let expected: serde_json::Value =
            serde_json::from_str(include_str!("../../../corpus/golden/xtce_array.json")).unwrap();
        assert_eq!(snapshot, expected);
    }

    #[test]
    fn command_arrays_and_inheritance_match_ruby_reference() {
        let result = parse(
            Path::new("command-array.xtce"),
            include_str!("../../../phase0/xtce-command-array.xtce"),
            "INST",
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        let snapshot = json!({
            "packets": result.packets.iter().map(|packet| json!({
                "name": packet.name,
                "length_bits": packet.length_bits,
                "items": packet.items.iter().map(|item| json!({
                    "name": item.name,
                    "bit_offset": item.bit_offset,
                    "bit_size": item.bit_size,
                    "data_type": match item.data_type { DataType::Uint => "UINT", DataType::Int => "INT", DataType::Float => "FLOAT", _ => panic!("unexpected data type") },
                    "array_size": item.array_size_bits,
                    "default": item.constraints.default_value.as_deref().map_or_else(|| json!([]), |value| numeric(value, item)),
                    "id_value": item.id_value.as_ref().map(|value| value.parse::<i64>().unwrap()),
                    "minimum": numeric(item.constraints.minimum.as_deref().unwrap(), item),
                    "maximum": numeric(item.constraints.maximum.as_deref().unwrap(), item),
                })).collect::<Vec<_>>(),
            })).collect::<Vec<_>>()
        });
        let expected: serde_json::Value = serde_json::from_str(include_str!(
            "../../../corpus/golden/xtce_command_array.json"
        ))
        .unwrap();
        assert_eq!(snapshot, expected);
        let packet = result
            .packets
            .iter()
            .find(|packet| packet.name == "SEND")
            .unwrap();
        assert_eq!(packet.items[0].location.line, 14);
        assert_eq!(
            packet.items[0]
                .constraints
                .default_value_location
                .as_ref()
                .unwrap()
                .line,
            20
        );
        assert_eq!(packet.items[1].location.line, 26);
        assert_eq!(packet.items[1].kind, ItemKind::ArrayParameter);
        assert_eq!(packet.items[1].array_length, Some(3));
    }

    #[test]
    fn enumerations_units_and_state_assignments_match_ruby_reference() {
        let result = parse(
            Path::new("enums.xtce"),
            include_str!("../../../phase0/xtce-enums.xtce"),
            "INST",
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        let telemetry = result
            .packets
            .iter()
            .find(|packet| packet.kind == PacketKind::Telemetry)
            .unwrap();
        let item = &telemetry.items[0];
        let states = |item: &ItemDefinition| {
            item.states
                .iter()
                .map(|state| (state.name.clone(), state.value.parse::<i64>().unwrap()))
                .collect::<std::collections::BTreeMap<_, _>>()
        };
        assert_eq!(item.states[0].location.line, 7);
        assert_eq!(item.units.as_ref().unwrap().location.line, 8);
        let snapshot = json!({
            "telemetry": {
                "states": states(item),
                "units": item.units.as_ref().map(|units| &units.abbreviation),
                "units_full": item.units.as_ref().map(|units| &units.name),
                "description": item.description,
            },
            "commands": result.packets.iter().filter(|packet| packet.kind == PacketKind::Command).map(|packet| {
                let item = &packet.items[0];
                json!({
                    "name": packet.name,
                    "states": states(item),
                    "default": numeric(item.constraints.default_value.as_deref().unwrap(), item),
                    "id_value": item.id_value.as_ref().map(|value| value.parse::<i64>().unwrap()),
                })
            }).collect::<Vec<_>>(),
        });
        let expected: serde_json::Value =
            serde_json::from_str(include_str!("../../../corpus/golden/xtce_enums.json")).unwrap();
        assert_eq!(snapshot, expected);
    }

    #[test]
    fn invalid_enumeration_is_source_located() {
        let source = include_str!("../../../phase0/xtce-enums.xtce")
            .replace("label=\"ON\" value=\"1\"", "label=\"ON\" value=\"bad\"");
        let result = parse(Path::new("invalid-enums.xtce"), &source, "INST");
        let error = result
            .diagnostics
            .iter()
            .find(|error| {
                error
                    .message
                    .contains("invalid XTCE enumeration value 'bad'")
            })
            .unwrap();
        assert_eq!(error.location.path, Path::new("invalid-enums.xtce"));
        assert_eq!(error.location.line, 7);
        assert!(result.packets.is_empty());
    }

    #[test]
    fn fixed_string_and_binary_types_match_ruby_reference() {
        let result = parse(
            Path::new("strings.xtce"),
            include_str!("../../../phase0/xtce-strings.xtce"),
            "INST",
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        let snapshot = json!({
            "packets": ([PacketKind::Telemetry, PacketKind::Command].iter().map(|kind| {
                let packet = result.packets.iter().find(|packet| packet.kind == *kind).unwrap();
                json!({
                    "name": packet.name,
                    "length_bits": packet.length_bits,
                    "items": packet.items.iter().map(|item| {
                        let bytes = item.constraints.default_value.as_ref().map(|value| {
                            if item.constraints.default_value_quoted {
                                value.as_bytes().to_vec()
                            } else {
                                value.as_bytes()[2..].chunks_exact(2).map(|pair| {
                                    u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap()
                                }).collect::<Vec<_>>()
                            }
                        });
                        json!({
                            "name": item.name,
                            "data_type": match item.data_type { DataType::String => "STRING", DataType::Block => "BLOCK", _ => panic!("unexpected data type") },
                            "bit_offset": item.bit_offset,
                            "bit_size": item.bit_size,
                            "default_bytes": bytes,
                        })
                    }).collect::<Vec<_>>()
                })
            }).collect::<Vec<_>>())
        });
        let expected: serde_json::Value =
            serde_json::from_str(include_str!("../../../corpus/golden/xtce_strings.json")).unwrap();
        assert_eq!(snapshot, expected);
    }

    #[test]
    fn malformed_string_sizes_and_defaults_are_diagnosed() {
        let source = include_str!("../../../phase0/xtce-strings.xtce");
        for (source, message, line) in [
            (
                source.replace(
                    "<FixedValue>32</FixedValue>",
                    "<FixedValue>bad</FixedValue>",
                ),
                "invalid XTCE fixed size",
                5,
            ),
            (
                source.replace("initialValue=\"0x0123\"", "initialValue=\"0x123\""),
                "invalid XTCE binary default",
                14,
            ),
        ] {
            let result = parse(Path::new("bad-string.xtce"), &source, "INST");
            let error = result
                .diagnostics
                .iter()
                .find(|error| error.message.contains(message))
                .unwrap_or_else(|| panic!("{message}: {:?}", result.diagnostics));
            assert_eq!(error.location.path, Path::new("bad-string.xtce"));
            assert_eq!(error.location.line, line);
            assert!(result.packets.is_empty());
        }
    }

    #[test]
    fn inherited_container_restrictions_match_ruby_reference() {
        let result = parse(
            Path::new("restrictions.xtce"),
            include_str!("../../../phase0/xtce-restrictions.xtce"),
            "INST",
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        let telemetry = result
            .packets
            .iter()
            .find(|packet| packet.kind == PacketKind::Telemetry)
            .unwrap();
        let command = result
            .packets
            .iter()
            .find(|packet| packet.kind == PacketKind::Command)
            .unwrap();
        let telemetry_item = &telemetry.items[0];
        let command_item = &command.items[0];
        assert_eq!(telemetry_item.location.line, 7);
        assert_eq!(
            command_item
                .constraints
                .default_value_location
                .as_ref()
                .unwrap()
                .line,
            25
        );
        let snapshot = json!({
            "telemetry": {
                "id_value": telemetry_item.id_value.as_ref().map(|value| value.parse::<i64>().unwrap()),
                "bit_offset": telemetry_item.bit_offset
            },
            "command": {
                "id_value": command_item.id_value.as_ref().map(|value| value.parse::<i64>().unwrap()),
                "default": numeric(command_item.constraints.default_value.as_deref().unwrap(), command_item),
                "bit_offset": command_item.bit_offset
            }
        });
        let expected: serde_json::Value = serde_json::from_str(include_str!(
            "../../../corpus/golden/xtce_restrictions.json"
        ))
        .unwrap();
        assert_eq!(snapshot, expected);
    }

    #[test]
    fn invalid_container_restrictions_are_source_located() {
        let source = include_str!("../../../phase0/xtce-restrictions.xtce").replace(
            "parameterRef=\"PKTID\" value=\"0x05\"",
            "parameterRef=\"MISSING\" value=\"0x05\"",
        );
        let result = parse(Path::new("bad-restriction.xtce"), &source, "INST");
        let error = result
            .diagnostics
            .iter()
            .find(|error| {
                error
                    .message
                    .contains("restriction item 'MISSING' not found")
            })
            .unwrap();
        assert_eq!(error.location.path, Path::new("bad-restriction.xtce"));
        assert_eq!(error.location.line, 10);
        assert!(result.packets.is_empty());
    }

    #[test]
    fn restriction_comparison_lists_and_operators() {
        let fixture = include_str!("../../../phase0/xtce-restrictions.xtce");
        let lists = fixture
            .replace(
                "<Comparison parameterRef=\"PKTID\" value=\"0x05\" comparisonOperator=\"==\"/>",
                "<ComparisonList><Comparison parameterRef=\"PKTID\" value=\"0x05\" comparisonOperator=\"==\"/></ComparisonList>",
            )
            .replace(
                "<Comparison parameterRef=\"OP\" value=\"7\"/>",
                "<ComparisonList><Comparison parameterRef=\"OP\" value=\"7\"/></ComparisonList>",
            );
        let result = parse(Path::new("lists.xtce"), &lists, "INST");
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        for (kind, id) in [(PacketKind::Telemetry, "5"), (PacketKind::Command, "7")] {
            let item = &result
                .packets
                .iter()
                .find(|packet| packet.kind == kind)
                .unwrap()
                .items[0];
            assert_eq!(item.id_value.as_deref(), Some(id));
        }

        let unsupported = fixture.replace("comparisonOperator=\"==\"", "comparisonOperator=\"!=\"");
        let result = parse(Path::new("operator.xtce"), &unsupported, "INST");
        let error = result
            .diagnostics
            .iter()
            .find(|error| {
                error
                    .message
                    .contains("unsupported XTCE comparison operator '!='")
            })
            .unwrap();
        assert_eq!(error.location.path, Path::new("operator.xtce"));
        assert_eq!(error.location.line, 10);
        assert!(result.packets.is_empty());
    }

    #[test]
    fn dynamic_layout_constructs_are_diagnosed_at_source() {
        let dynamic = "<DynamicValue><ParameterInstanceRef parameterRef=\"SIZE\"/></DynamicValue>";
        let cases = [
            (
                include_str!("../../../phase0/xtce-offsets.xtce")
                    .replace("<FixedValue>24</FixedValue>", dynamic),
                13,
            ),
            (
                include_str!("../../../phase0/xtce-array.xtce").replacen(
                    "<FixedValue>3</FixedValue>",
                    dynamic,
                    1,
                ),
                24,
            ),
            (
                include_str!("../../../phase0/xtce-strings.xtce").replacen(
                    "<Fixed><FixedValue>32</FixedValue></Fixed>",
                    dynamic,
                    1,
                ),
                5,
            ),
        ];
        for (source, line) in cases {
            let result = parse(Path::new("dynamic.xtce"), &source, "INST");
            let error = result
                .diagnostics
                .iter()
                .find(|error| {
                    error
                        .message
                        .contains("unsupported XTCE element 'DynamicValue'")
                })
                .unwrap_or_else(|| panic!("{:?}", result.diagnostics));
            assert_eq!(error.location.path, Path::new("dynamic.xtce"));
            assert_eq!(error.location.line, line);
            assert!(result.packets.is_empty());
        }
    }

    #[test]
    fn fixed_entry_offsets_match_ruby_reference() {
        let result = parse(
            Path::new("offsets.xtce"),
            include_str!("../../../phase0/xtce-offsets.xtce"),
            "INST",
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        let packet = &result.packets[0];
        let mut items = packet.items.iter().collect::<Vec<_>>();
        items.sort_by(|left, right| left.name.cmp(&right.name));
        let snapshot = json!({
            "length_bits": packet.length_bits,
            "items": items.iter().map(|item| json!({
                "name": item.name, "bit_offset": item.bit_offset, "bit_size": item.bit_size,
            })).collect::<Vec<_>>(),
        });
        let expected: serde_json::Value =
            serde_json::from_str(include_str!("../../../corpus/golden/xtce_offsets.json")).unwrap();
        assert_eq!(snapshot, expected);
    }

    #[test]
    fn unsupported_entry_offsets_are_source_located() {
        let source = include_str!("../../../phase0/xtce-offsets.xtce").replace(
            "referenceLocation=\"previousEntry\"",
            "referenceLocation=\"nextEntry\"",
        );
        let result = parse(Path::new("bad-offset.xtce"), &source, "INST");
        let error = result
            .diagnostics
            .iter()
            .find(|error| {
                error
                    .message
                    .contains("unsupported XTCE referenceLocation 'nextEntry'")
            })
            .unwrap();
        assert_eq!(error.location.path, Path::new("bad-offset.xtce"));
        assert_eq!(error.location.line, 14);
        assert!(result.packets.is_empty());
    }

    #[test]
    fn mixed_byte_orders_match_ruby_reference() {
        let result = parse(
            Path::new("byte-order.xtce"),
            include_str!("../../../phase0/xtce-byte-order.xtce"),
            "INST",
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        let order = |value| match value {
            ByteOrder::BigEndian => "BIG_ENDIAN",
            ByteOrder::LittleEndian => "LITTLE_ENDIAN",
        };
        let group = |kind| {
            result.packets.iter().filter(|packet| packet.kind == kind).map(|packet| json!({
            "name": packet.name,
            "byte_order": order(packet.byte_order),
            "items": packet.items.iter().map(|item| json!({
                "name": item.name, "byte_order": order(item.byte_order.unwrap_or(packet.byte_order)),
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>()
        };
        let snapshot = json!({"telemetry": group(PacketKind::Telemetry), "command": group(PacketKind::Command)});
        let expected: serde_json::Value =
            serde_json::from_str(include_str!("../../../corpus/golden/xtce_byte_order.json"))
                .unwrap();
        assert_eq!(snapshot, expected);
    }

    #[test]
    fn invalid_byte_order_is_source_located() {
        let source = include_str!("../../../phase0/xtce-byte-order.xtce")
            .replace("byteSignificance=\"1\"", "byteSignificance=\"2\"");
        let result = parse(Path::new("invalid-byte-order.xtce"), &source, "INST");
        let error = result
            .diagnostics
            .iter()
            .find(|error| error.message.contains("unsupported XTCE byte order"))
            .unwrap();
        assert_eq!(error.location.path, Path::new("invalid-byte-order.xtce"));
        assert_eq!(error.location.line, 5);
        assert!(result.packets.is_empty());
    }

    #[test]
    fn empty_byte_order_is_source_located() {
        let source = include_str!("../../../phase0/xtce-byte-order.xtce").replacen(
            "<Byte byteSignificance=\"0\"/><Byte byteSignificance=\"1\"/>",
            "",
            1,
        );
        let result = parse(Path::new("empty-byte-order.xtce"), &source, "INST");
        let error = result
            .diagnostics
            .iter()
            .find(|error| {
                error
                    .message
                    .contains("ByteOrderList requires Byte entries")
            })
            .unwrap();
        assert_eq!(error.location.path, Path::new("empty-byte-order.xtce"));
        assert_eq!(error.location.line, 5);
        assert!(result.packets.is_empty());
    }

    #[test]
    fn invalid_command_inheritance_and_arrays_are_diagnosed() {
        let source = include_str!("../../../phase0/xtce-command-array.xtce");
        let cases = [
            (
                source.replace("metaCommandRef=\"BASE\"", "metaCommandRef=\"MISSING\""),
                "BaseMetaCommand 'MISSING' not found",
                18,
            ),
            (
                source.replace("argumentName=\"OP\"", "argumentName=\"MISSING\""),
                "assigned argument 'MISSING' not found",
                20,
            ),
            (
                source.replace("parameterRef=\"VALUES\"", "parameterRef=\"MISSING\""),
                "parameterRef 'MISSING' not found",
                26,
            ),
            (
                source.replace("arrayTypeRef=\"BYTE_TYPE\"", "arrayTypeRef=\"MISSING\""),
                "arrayTypeRef 'MISSING' not found",
                26,
            ),
        ];
        for (source, message, line) in cases {
            let result = parse(Path::new("bad-command-array.xtce"), &source, "INST");
            let error = result
                .diagnostics
                .iter()
                .find(|error| error.message.contains(message))
                .unwrap_or_else(|| panic!("{message}: {:?}", result.diagnostics));
            assert_eq!(error.location.path, Path::new("bad-command-array.xtce"));
            assert_eq!(error.location.line, line);
            assert!(result.packets.is_empty());
        }
    }

    #[test]
    fn command_container_inheritance_uses_final_base_command_items() {
        let source = r#"<SpaceSystem name="INST"><CommandMetaData>
<ArgumentTypeSet><IntegerArgumentType name="T"><IntegerDataEncoding encoding="unsigned" sizeInBits="8"/></IntegerArgumentType></ArgumentTypeSet>
<MetaCommandSet>
<MetaCommand name="BASE"><ArgumentList><Argument name="OP" argumentTypeRef="T"/></ArgumentList><CommandContainer name="BASE_C"><EntryList><ArgumentRefEntry argumentRef="OP"/></EntryList></CommandContainer></MetaCommand>
<MetaCommand name="MIDDLE"><CommandContainer name="MIDDLE_C"/><BaseMetaCommand metaCommandRef="BASE"><ArgumentAssignmentList><ArgumentAssignment argumentName="OP" argumentValue="5"/></ArgumentAssignmentList></BaseMetaCommand></MetaCommand>
<MetaCommand name="CHILD"><CommandContainer name="CHILD_C"><BaseContainer containerRef="MIDDLE_C"/></CommandContainer></MetaCommand>
</MetaCommandSet></CommandMetaData></SpaceSystem>"#;
        let result = parse(Path::new("base.xtce"), source, "INST");
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        let child = result
            .packets
            .iter()
            .find(|packet| packet.name == "CHILD")
            .unwrap();
        assert_eq!(child.items[0].id_value.as_deref(), Some("5"));
        assert_eq!(
            child.items[0].constraints.default_value.as_deref(),
            Some("5")
        );
    }

    #[test]
    fn invalid_array_and_base_references_are_source_located() {
        let missing_base = r#"<SpaceSystem name="A"><TelemetryMetaData><ContainerSet><SequenceContainer name="P">
 <BaseContainer containerRef="MISSING"/>
</SequenceContainer></ContainerSet></TelemetryMetaData></SpaceSystem>"#;
        let result = parse(Path::new("invalid-array.xtce"), missing_base, "A");
        let error = result
            .diagnostics
            .iter()
            .find(|error| error.message.contains("BaseContainer 'MISSING' not found"))
            .unwrap();
        assert_eq!((error.location.line, error.location.column), (2, 2));
        assert!(result.packets.is_empty());

        let bad_index = include_str!("../../../phase0/xtce-array.xtce").replace(
            "<FixedValue>3</FixedValue>",
            "<FixedValue>invalid</FixedValue>",
        );
        let result = parse(Path::new("invalid-array.xtce"), &bad_index, "A");
        let error = result
            .diagnostics
            .iter()
            .find(|error| error.message.contains("invalid XTCE array index"))
            .unwrap();
        assert_eq!(error.location.path, Path::new("invalid-array.xtce"));
        assert_eq!(error.location.line, 24);
        assert!(result.packets.is_empty());

        let overflow = include_str!("../../../phase0/xtce-array.xtce")
            .replace(
                "<FixedValue>0</FixedValue>",
                "<FixedValue>-9223372036854775808</FixedValue>",
            )
            .replace(
                "<FixedValue>1</FixedValue>",
                "<FixedValue>9223372036854775807</FixedValue>",
            );
        let result = parse(Path::new("overflow-array.xtce"), &overflow, "A");
        assert!(result.diagnostics.iter().any(|error| error
            .message
            .contains("XTCE array dimensions exceed the supported range")));
        assert!(result.packets.is_empty());
    }

    #[test]
    fn malformed_xtce_cases_compare_with_ruby() {
        let cases: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../../../corpus/golden/xtce_diagnostics.json"))
                .unwrap();
        assert_eq!(cases.len(), 14);
        for case in cases {
            let name = case["name"].as_str().unwrap();
            let source = case["source"].as_str().unwrap();
            assert!(!case["error"].is_null(), "{name}");
            let (expected, line, column) = match name {
                "missing_parameter" => ("parameterRef 'MISSING' not found", 2, 3),
                "missing_parameter_type" => ("parameterTypeRef 'MISSING' not found", 2, 3),
                "missing_argument" => ("argumentRef 'MISSING' not found", 2, 3),
                "missing_argument_type" => ("argumentTypeRef 'MISSING' not found", 2, 3),
                "missing_base" => ("BaseContainer 'MISSING' not found", 2, 3),
                "missing_base_command" => ("BaseMetaCommand 'MISSING' not found", 2, 3),
                "missing_array_argument" => ("parameterRef 'MISSING' not found", 2, 3),
                "missing_array_argument_type" => ("arrayTypeRef 'MISSING' not found", 2, 3),
                "invalid_polynomial_exponent" | "invalid_polynomial_coefficient" => {
                    ("invalid or unsupported XTCE polynomial term", 2, 3)
                }
                "invalid_alarm_value" => ("invalid XTCE alarm value 'bad'", 2, 3),
                "invalid_enumeration_value" => ("invalid XTCE enumeration value 'bad'", 2, 3),
                "invalid_fixed_size" => ("invalid XTCE fixed size", 2, 3),
                "malformed_xml" => ("invalid XTCE XML", 3, 1),
                _ => panic!("unexpected case: {name}"),
            };
            if let Some(ruby_line) = case["error"]["line"].as_u64() {
                assert_eq!(ruby_line as usize, line, "{name}");
            }
            let result = parse(Path::new("invalid.xtce"), source, "INST");
            let error = result
                .diagnostics
                .iter()
                .find(|error| error.message.contains(expected))
                .unwrap_or_else(|| panic!("{name}: {:?}", result.diagnostics));
            assert_eq!(error.location.path, Path::new("invalid.xtce"));
            assert_eq!(
                (error.location.line, error.location.column),
                (line, column),
                "{name}"
            );
            assert!(result.packets.is_empty(), "{name}");
        }
    }

    #[test]
    fn unsupported_calibrators_and_invalid_alarm_values_are_source_located() {
        let source = r#"<SpaceSystem name="A"><TelemetryMetaData><ParameterTypeSet>
  <IntegerParameterType name="T"><IntegerDataEncoding>
    <DefaultCalibrator><SplineCalibrator/></DefaultCalibrator>
  </IntegerDataEncoding><DefaultAlarm><StaticAlarmRanges>
    <WarningRange minInclusive="bad"/>
  </StaticAlarmRanges></DefaultAlarm></IntegerParameterType>
</ParameterTypeSet></TelemetryMetaData></SpaceSystem>"#;
        let result = parse(Path::new("bad-calibration.xtce"), source, "A");
        for (message, line) in [
            ("unsupported XTCE element 'SplineCalibrator'", 3),
            ("invalid XTCE alarm value 'bad'", 5),
        ] {
            let error = result
                .diagnostics
                .iter()
                .find(|error| error.message.contains(message))
                .unwrap_or_else(|| panic!("{message}: {:?}", result.diagnostics));
            assert_eq!(error.location.path, Path::new("bad-calibration.xtce"));
            assert_eq!(error.location.line, line);
        }
        assert!(result.packets.is_empty());

        let source = include_str!("../../../phase0/xtce-calibration.xtce")
            .replace("exponent=\"2\"", "exponent=\"4097\"");
        let result = parse(Path::new("exponent.xtce"), &source, "INST");
        let error = result
            .diagnostics
            .iter()
            .find(|error| {
                error
                    .message
                    .contains("invalid or unsupported XTCE polynomial term")
            })
            .unwrap();
        assert_eq!((error.location.line, error.location.column), (10, 15));
        assert!(result.packets.is_empty());
    }

    #[test]
    fn malformed_commands_report_the_offending_element() {
        let cases = [
            ("<SpaceSystem name=\"A\"><CommandMetaData><MetaCommandSet><MetaCommand name=\"SET\"><CommandContainer><EntryList>\n  <ArgumentRefEntry argumentRef=\"MISSING\"/>\n</EntryList></CommandContainer></MetaCommand></MetaCommandSet></CommandMetaData></SpaceSystem>", "argumentRef 'MISSING' not found", 2),
            ("<SpaceSystem name=\"A\"><CommandMetaData><ArgumentTypeSet>\n <IntegerArgumentType name=\"T\" initialValue=\"MAX\"/>\n</ArgumentTypeSet><MetaCommandSet><MetaCommand name=\"SET\"><ArgumentList><Argument name=\"V\" argumentTypeRef=\"T\"/></ArgumentList><CommandContainer><EntryList><ArgumentRefEntry argumentRef=\"V\"/></EntryList></CommandContainer></MetaCommand></MetaCommandSet></CommandMetaData></SpaceSystem>", "invalid XTCE numeric value 'MAX'", 2),
            ("<SpaceSystem name=\"A\"><CommandMetaData><MetaCommandSet><MetaCommand name=\"SET\">\n  <UnsupportedInheritance/>\n</MetaCommand></MetaCommandSet></CommandMetaData></SpaceSystem>", "unsupported XTCE element 'UnsupportedInheritance'", 2),
        ];
        for (source, message, line) in cases {
            let result = parse(Path::new("bad-command.xtce"), source, "A");
            let error = result
                .diagnostics
                .iter()
                .find(|error| error.message.contains(message))
                .unwrap_or_else(|| panic!("{message}: {:?}", result.diagnostics));
            assert_eq!(error.location.path, Path::new("bad-command.xtce"));
            assert_eq!(error.location.line, line);
            assert!(result.packets.is_empty());
        }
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

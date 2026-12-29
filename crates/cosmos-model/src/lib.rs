//! Packet definition model and source-located command/telemetry parsing.

mod xtce;

use cosmos_config::{
    is_partial_render_path, load_project, parse_document, ConfigDocument, Diagnostic,
    DiagnosticSeverity, ProjectConfig, SourceLocation, TargetConfig,
};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelOrigin {
    Source,
    ReservedTelemetryItem,
    SystemMetaTelemetry,
    SystemMetaCommand,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ItemDefinition {
    pub name: String,
    pub id_value: Option<String>,
    pub bit_offset: i64,
    pub bit_size: usize,
    pub data_type: DataType,
    /// Item-specific order, or the packet's default when absent.
    pub byte_order: Option<ByteOrder>,
    pub kind: ItemKind,
    pub array_size_bits: Option<i64>,
    pub array_length: Option<i64>,
    pub constraints: ValueConstraints,
    pub description: Option<String>,
    pub location: SourceLocation,
    pub origin: ModelOrigin,
    pub source_statements: Vec<cosmos_config::ConfigStatement>,
    pub states: Vec<StateDefinition>,
    pub limits: Vec<LimitSetDefinition>,
    pub limits_response: Option<LimitsResponseDefinition>,
    pub conversions: Vec<ConversionDefinition>,
    pub generic_conversions: Vec<cosmos_config::RawConfigBlock>,
    pub metadata: HashMap<String, Vec<String>>,
    pub units: Option<Units>,
    pub format_string: Option<String>,
    pub required: bool,
    pub overflow: Option<String>,
    pub overlap: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ValueConstraints {
    pub minimum: Option<String>,
    pub minimum_location: Option<SourceLocation>,
    pub maximum: Option<String>,
    pub maximum_location: Option<SourceLocation>,
    pub default_value: Option<String>,
    pub default_value_location: Option<SourceLocation>,
    pub default_value_quoted: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NumericConstraint {
    Integer(i128),
    Float(f64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateDefinition {
    pub name: String,
    pub value: String,
    pub color: Option<String>,
    pub hazardous: bool,
    pub description: Option<String>,
    pub location: SourceLocation,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LimitSetDefinition {
    pub name: String,
    pub persistence: String,
    pub enabled: String,
    /// Numeric strings normalized for parsing; original arguments remain in source statements.
    pub thresholds: Vec<String>,
    pub location: SourceLocation,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LimitsResponseDefinition {
    pub class_name: String,
    pub arguments: Vec<String>,
    pub location: SourceLocation,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ConversionDefinition {
    PolynomialRead {
        coefficients: Vec<f64>,
        location: SourceLocation,
    },
    PolynomialWrite {
        coefficients: Vec<f64>,
        location: SourceLocation,
    },
    NamedRead {
        name: String,
        arguments: Vec<String>,
        location: SourceLocation,
    },
    NamedWrite {
        name: String,
        arguments: Vec<String>,
        location: SourceLocation,
    },
    SegmentedRead {
        arguments: Vec<String>,
        location: SourceLocation,
    },
    SegmentedWrite {
        arguments: Vec<String>,
        location: SourceLocation,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessorDefinition {
    pub name: String,
    pub class_name: String,
    pub arguments: Vec<String>,
    pub location: SourceLocation,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Units {
    pub name: String,
    pub abbreviation: String,
    pub location: SourceLocation,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PacketDefinition {
    pub target: String,
    pub name: String,
    pub kind: PacketKind,
    pub byte_order: ByteOrder,
    pub description: Option<String>,
    pub items: Vec<ItemDefinition>,
    pub length_bits: usize,
    pub location: SourceLocation,
    pub origin: ModelOrigin,
    pub source_statements: Vec<cosmos_config::ConfigStatement>,
    pub processors: Vec<ProcessorDefinition>,
    pub allow_short: bool,
    pub disabled: bool,
    pub disable_messages: bool,
    pub hidden: bool,
    pub hazardous_description: Option<String>,
    pub metadata: HashMap<String, Vec<String>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PacketParseResult {
    pub packets: Vec<PacketDefinition>,
    pub overrides: Vec<PacketOverride>,
    pub limits_group_statements: Vec<cosmos_config::ConfigStatement>,
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PacketOverride {
    pub target: String,
    pub packet: String,
    pub item: Option<String>,
    pub statement: cosmos_config::ConfigStatement,
    pub generic_block: Option<cosmos_config::RawConfigBlock>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TargetModel {
    pub config: TargetConfig,
    pub packets: Vec<PacketDefinition>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProjectModel {
    pub config: ProjectConfig,
    pub targets: HashMap<String, TargetModel>,
    pub packets: Vec<PacketDefinition>,
    pub limits_groups: Vec<LimitsGroup>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LimitsGroup {
    pub name: String,
    pub items: Vec<LimitsGroupItem>,
    pub location: SourceLocation,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LimitsGroupItem {
    pub target: String,
    pub packet: String,
    pub item: String,
    pub location: SourceLocation,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProjectModelLoad {
    pub project: Option<ProjectModel>,
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Clone, Debug)]
struct ExpandedSource {
    source: String,
    locations: Vec<SourceLocation>,
    columns: Vec<Vec<usize>>,
}

#[derive(Clone, Debug)]
struct TemplateExpansion {
    source: ExpandedSource,
    diagnostics: Vec<Diagnostic>,
}

#[derive(Clone, Debug)]
enum MacroFormatPart {
    Literal(String),
    Name { width: usize },
    Index { width: usize, zero_pad: bool },
}

#[derive(Clone, Debug)]
struct MacroAppend {
    indices: Vec<i64>,
    format: Vec<MacroFormatPart>,
    item_start: usize,
    location: SourceLocation,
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

fn parse_render(line: &str) -> Option<(String, HashMap<String, i64>)> {
    let expression = line.strip_prefix("<%=")?.strip_suffix("%>")?.trim();
    let remainder = expression.strip_prefix("render")?;
    if !remainder.starts_with(char::is_whitespace) {
        return None;
    }
    let mut remainder = remainder.trim_start();
    let quote = remainder.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    remainder = &remainder[1..];
    let end_quote = remainder.find(quote)?;
    let name = remainder[..end_quote].to_string();
    remainder = &remainder[end_quote + 1..];

    let mut locals = HashMap::new();
    let remainder = remainder.trim();
    if !remainder.is_empty() {
        let entries = remainder.strip_prefix(',')?.trim_start();
        let entries = entries.strip_prefix("locals:")?.trim();
        let entries = entries.strip_prefix('{')?.strip_suffix('}')?.trim();
        if !entries.is_empty() {
            for entry in entries.split(',') {
                let (variable, value) = entry.split_once(':')?;
                let variable = variable.trim();
                if !is_supported_local_identifier(variable) {
                    return None;
                }
                locals.insert(variable.to_string(), value.trim().parse::<i64>().ok()?);
            }
        }
    }

    Some((name, locals))
}

fn is_supported_local_identifier(variable: &str) -> bool {
    let mut variable_chars = variable.chars();
    variable_chars.next().is_some_and(|character| {
        character.is_ascii_lowercase() || character == '_' || !character.is_ascii()
    }) && variable_chars.all(|character| {
        character.is_ascii_alphanumeric() || character == '_' || !character.is_ascii()
    }) && !matches!(
        variable,
        "__ENCODING__"
            | "__FILE__"
            | "__LINE__"
            | "alias"
            | "and"
            | "begin"
            | "break"
            | "case"
            | "class"
            | "def"
            | "do"
            | "else"
            | "elsif"
            | "end"
            | "ensure"
            | "false"
            | "for"
            | "if"
            | "in"
            | "module"
            | "next"
            | "nil"
            | "not"
            | "or"
            | "redo"
            | "rescue"
            | "retry"
            | "return"
            | "self"
            | "super"
            | "then"
            | "true"
            | "undef"
            | "unless"
            | "until"
            | "when"
            | "while"
            | "yield"
    )
}

fn parse_loop(line: &str) -> Option<(String, i64, i64)> {
    let expression = line.strip_prefix("<%")?.strip_suffix("%>")?.trim();
    let each = expression.find("each do |")?;
    let variable_start = each + "each do |".len();
    let variable_end = expression[variable_start..].find('|')? + variable_start;
    let variable = expression[variable_start..variable_end].trim().to_string();
    if !is_supported_local_identifier(&variable)
        || !expression[variable_end + 1..].trim().is_empty()
    {
        return None;
    }
    let range = expression[..each].trim().strip_suffix('.')?.trim();
    let range = range.strip_prefix('(')?.strip_suffix(')')?;
    let (minimum, maximum) = range.split_once("..")?;
    Some((
        variable,
        minimum.trim().parse::<i64>().ok()?,
        maximum.trim().parse::<i64>().ok()?,
    ))
}

fn parse_macro_format(format: &str) -> Option<Vec<MacroFormatPart>> {
    let mut parts = Vec::new();
    let mut literal = String::new();
    let mut characters = format.chars().peekable();
    let mut names = 0;
    let mut indices = 0;

    while let Some(character) = characters.next() {
        if character != '%' {
            literal.push(character);
            continue;
        }
        if characters.peek() == Some(&'%') {
            characters.next();
            literal.push('%');
            continue;
        }
        if !literal.is_empty() {
            parts.push(MacroFormatPart::Literal(std::mem::take(&mut literal)));
        }

        let zero_pad = characters.peek() == Some(&'0');
        if zero_pad {
            characters.next();
        }
        let mut width = 0usize;
        let mut has_width = false;
        while let Some(character) = characters.peek().copied() {
            let Some(digit) = character.to_digit(10) else {
                break;
            };
            width = width.checked_mul(10)?.checked_add(digit as usize)?;
            has_width = true;
            characters.next();
        }
        match characters.next()? {
            's' => {
                if zero_pad {
                    return None;
                }
                names += 1;
                parts.push(MacroFormatPart::Name {
                    width: if has_width { width } else { 0 },
                });
            }
            'd' => {
                indices += 1;
                parts.push(MacroFormatPart::Index {
                    width: if has_width { width } else { 0 },
                    zero_pad,
                });
            }
            _ => return None,
        }
    }

    if !literal.is_empty() {
        parts.push(MacroFormatPart::Literal(literal));
    }
    (names == 1 && indices == 1).then_some(parts)
}

fn format_macro_name(parts: &[MacroFormatPart], name: &str, index: i64) -> String {
    let mut result = String::new();
    for part in parts {
        match part {
            MacroFormatPart::Literal(value) => result.push_str(value),
            MacroFormatPart::Name { width } => {
                for _ in name.len()..*width {
                    result.push(' ');
                }
                result.push_str(name);
            }
            MacroFormatPart::Index { width, zero_pad } => {
                let value = index.to_string();
                if *zero_pad && value.starts_with('-') {
                    result.push('-');
                    for _ in value.len()..*width {
                        result.push('0');
                    }
                    result.push_str(&value[1..]);
                } else {
                    for _ in value.len()..*width {
                        result.push(if *zero_pad { '0' } else { ' ' });
                    }
                    result.push_str(&value);
                }
            }
        }
    }
    result
}

fn macro_indices(first: i64, last: i64) -> Option<Vec<i64>> {
    let count = (i128::from(first) - i128::from(last)).unsigned_abs() + 1;
    if count > 100_000 {
        return None;
    }
    if first <= last {
        Some((first..=last).collect())
    } else {
        Some((last..=first).rev().collect())
    }
}

fn replace_erbs(
    line: &str,
    target_name: &str,
    locals: &HashMap<String, i64>,
) -> Result<(String, Vec<usize>), (&'static str, usize)> {
    let mut output = String::new();
    let mut columns = Vec::new();
    let mut source_column = 1;
    let mut remaining = line;
    while let Some(start) = remaining.find("<%") {
        let literal = &remaining[..start];
        output.push_str(literal);
        for _ in literal.chars() {
            columns.push(source_column);
            source_column += 1;
        }
        if !remaining[start..].starts_with("<%=") {
            return Err(("unsupported ERB control expression", source_column));
        }
        let expression_start = start + 3;
        let Some(end) = remaining[expression_start..].find("%>") else {
            return Err(("unsupported ERB expression", source_column));
        };
        let expression = remaining[expression_start..expression_start + end].trim();
        let value = if expression == "@target_name" {
            target_name.to_string()
        } else if let Some(value) = locals.get(expression) {
            value.to_string()
        } else {
            return Err(("unsupported ERB expression", source_column));
        };
        if value.contains('\n') {
            return Err(("ERB expression expands to multiple lines", source_column));
        }
        output.push_str(&value);
        columns.extend(std::iter::repeat(source_column).take(value.chars().count()));
        let expression_end = expression_start + end + 2;
        source_column += remaining[start..expression_end].chars().count();
        remaining = &remaining[expression_end..];
    }
    output.push_str(remaining);
    for _ in remaining.chars() {
        columns.push(source_column);
        source_column += 1;
    }
    columns.push(source_column);
    Ok((output, columns))
}

fn find_matching_end(lines: &[&str], start: usize) -> Option<usize> {
    let mut depth = 0;
    for (index, line) in lines.iter().enumerate().skip(start) {
        let trimmed = line.trim();
        if parse_loop(trimmed).is_some() {
            depth += 1;
        } else if is_erb_end(trimmed) {
            depth -= 1;
            if depth == 0 {
                return Some(index);
            }
        }
    }
    None
}

fn is_erb_end(line: &str) -> bool {
    line.strip_prefix("<%")
        .and_then(|line| line.strip_suffix("%>"))
        .is_some_and(|expression| expression.trim() == "end")
}

fn expand_lines(
    path: &Path,
    lines: &[&str],
    range: std::ops::Range<usize>,
    target_name: &str,
    locals: &HashMap<String, i64>,
    stack: &[PathBuf],
    validation_only: bool,
) -> TemplateExpansion {
    let mut source = String::new();
    let mut locations = Vec::new();
    let mut columns = Vec::new();
    let mut diagnostics = Vec::new();
    let mut index = range.start;

    while index < range.end {
        let line = lines[index];
        let trimmed = line.trim();
        let column = line
            .chars()
            .take_while(|character| character.is_whitespace())
            .count()
            + 1;

        if trimmed.starts_with('#') {
            source.push_str(line);
            source.push('\n');
            locations.push(SourceLocation {
                path: path.to_path_buf(),
                line: index + 1,
                column,
            });
            columns.push((1..=line.chars().count() + 1).collect());
            index += 1;
            continue;
        }

        if let Some((variable, minimum, maximum)) = parse_loop(trimmed) {
            let Some(matching_end) = find_matching_end(lines, index) else {
                diagnostics.push(diagnostic(
                    "unterminated ERB loop",
                    SourceLocation {
                        path: path.to_path_buf(),
                        line: index + 1,
                        column,
                    },
                ));
                break;
            };
            let emit = !validation_only && minimum <= maximum;
            let last = if emit { maximum } else { minimum };
            for value in minimum..=last {
                let mut loop_locals = locals.clone();
                loop_locals.insert(variable.clone(), value);
                let expansion = expand_lines(
                    path,
                    lines,
                    index + 1..matching_end,
                    target_name,
                    &loop_locals,
                    stack,
                    !emit,
                );
                diagnostics.extend(expansion.diagnostics);
                if emit {
                    source.push_str(&expansion.source.source);
                    locations.extend(expansion.source.locations);
                    columns.extend(expansion.source.columns);
                }
            }
            index = matching_end + 1;
            continue;
        }

        if is_erb_end(trimmed) {
            diagnostics.push(diagnostic(
                "ERB end has no matching supported loop",
                SourceLocation {
                    path: path.to_path_buf(),
                    line: index + 1,
                    column,
                },
            ));
            index += 1;
            continue;
        }

        if let Some(comment) = trimmed.strip_prefix("<%#") {
            let message = match comment.find("%>") {
                None => Some("unterminated ERB comment"),
                Some(end) if !comment[end + 2..].trim().is_empty() => {
                    Some("unsupported text after ERB comment")
                }
                Some(_) => None,
            };
            if let Some(message) = message {
                diagnostics.push(diagnostic(
                    message,
                    SourceLocation {
                        path: path.to_path_buf(),
                        line: index + 1,
                        column,
                    },
                ));
            }
            index += 1;
            continue;
        }

        if let Some((partial, partial_locals)) = parse_render(trimmed) {
            if validation_only {
                index += 1;
                continue;
            }
            if !is_partial_render_path(&partial) {
                diagnostics.push(diagnostic(
                    format!("partial name '{partial}' must begin with an underscore"),
                    SourceLocation {
                        path: path.to_path_buf(),
                        line: index + 1,
                        column,
                    },
                ));
                index += 1;
                continue;
            }
            let partial_path = path
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .join(partial);
            let recursive = stack.contains(&partial_path)
                || fs::canonicalize(&partial_path).is_ok_and(|partial| {
                    stack
                        .iter()
                        .any(|entry| fs::canonicalize(entry).is_ok_and(|entry| entry == partial))
                });
            if recursive {
                diagnostics.push(diagnostic(
                    "recursive render detected",
                    SourceLocation {
                        path: path.to_path_buf(),
                        line: index + 1,
                        column,
                    },
                ));
                index += 1;
                continue;
            }
            let mut merged_locals = locals.clone();
            merged_locals.extend(partial_locals);
            match fs::read_to_string(&partial_path) {
                Ok(partial_source) => {
                    let expansion = expand_template(
                        &partial_path,
                        &partial_source,
                        target_name,
                        &merged_locals,
                        stack,
                    );
                    diagnostics.extend(expansion.diagnostics);
                    source.push_str(&expansion.source.source);
                    locations.extend(expansion.source.locations);
                    columns.extend(expansion.source.columns);
                }
                Err(exception) => diagnostics.push(diagnostic(
                    format!("cannot render '{}': {exception}", partial_path.display()),
                    SourceLocation {
                        path: path.to_path_buf(),
                        line: index + 1,
                        column,
                    },
                )),
            }
            index += 1;
            continue;
        }

        if trimmed.starts_with("<%") {
            if trimmed.starts_with("<%=") {
                match replace_erbs(
                    line,
                    if validation_only {
                        "TARGET"
                    } else {
                        target_name
                    },
                    locals,
                ) {
                    Ok((expanded, line_columns)) => {
                        source.push_str(&expanded);
                        source.push('\n');
                        locations.push(SourceLocation {
                            path: path.to_path_buf(),
                            line: index + 1,
                            column,
                        });
                        columns.push(line_columns);
                    }
                    Err((message, error_column)) => diagnostics.push(diagnostic(
                        message,
                        SourceLocation {
                            path: path.to_path_buf(),
                            line: index + 1,
                            column: error_column,
                        },
                    )),
                }
            } else {
                diagnostics.push(diagnostic(
                    "unsupported ERB control expression",
                    SourceLocation {
                        path: path.to_path_buf(),
                        line: index + 1,
                        column,
                    },
                ));
            }
            index += 1;
            continue;
        }

        let (expanded, line_columns) = match replace_erbs(
            line,
            if validation_only {
                "TARGET"
            } else {
                target_name
            },
            locals,
        ) {
            Ok(expanded) => expanded,
            Err((message, error_column)) => {
                diagnostics.push(diagnostic(
                    message,
                    SourceLocation {
                        path: path.to_path_buf(),
                        line: index + 1,
                        column: error_column,
                    },
                ));
                index += 1;
                continue;
            }
        };
        source.push_str(&expanded);
        source.push('\n');
        locations.push(SourceLocation {
            path: path.to_path_buf(),
            line: index + 1,
            column,
        });
        columns.push(line_columns);
        index += 1;
    }

    TemplateExpansion {
        source: ExpandedSource {
            source,
            locations,
            columns,
        },
        diagnostics,
    }
}

fn expand_template(
    path: &Path,
    source: &str,
    target_name: &str,
    locals: &HashMap<String, i64>,
    stack: &[PathBuf],
) -> TemplateExpansion {
    let mut next_stack = stack.to_vec();
    next_stack.push(path.to_path_buf());
    let lines: Vec<&str> = source.lines().collect();
    expand_lines(
        path,
        &lines,
        0..lines.len(),
        target_name,
        locals,
        &next_stack,
        false,
    )
}

fn remap_document(document: &mut ConfigDocument, expanded: &ExpandedSource) {
    let remap = |location: &mut SourceLocation| {
        let index = location.line.saturating_sub(1);
        let original = expanded.locations.get(index).expect("expanded source line");
        let column = expanded
            .columns
            .get(index)
            .and_then(|columns| columns.get(location.column.saturating_sub(1)))
            .copied()
            .expect("expanded source column");
        *location = original.clone();
        location.column = column;
    };
    for statement in &mut document.statements {
        remap(&mut statement.location);
    }
    for diagnostic in &mut document.diagnostics {
        remap(&mut diagnostic.location);
    }
    for block in &mut document.generic_blocks {
        remap(&mut block.location);
        if let Some(end_location) = &mut block.end_location {
            remap(end_location);
        }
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
    let array_size_bits = if matches!(kind, ItemKind::ArrayItem | ItemKind::ArrayParameter) {
        Some(parse_array_size(statement, 4, bit_size)?)
    } else {
        None
    };
    let array_length = array_size_bits
        .filter(|size| *size > 0)
        .map(|size| size / bit_size as i64);
    let description_index = match statement.keyword.as_str() {
        "ID_ITEM" | "ARRAY_ITEM" | "ARRAY_PARAMETER" => 5,
        "PARAMETER" | "ID_PARAMETER"
            if matches!(data_type, DataType::Uint | DataType::Int | DataType::Float) =>
        {
            7
        }
        "PARAMETER" | "ID_PARAMETER" => 5,
        _ => 4,
    };
    let description = statement.arguments.get(description_index).cloned();
    let constraints = match statement.keyword.as_str() {
        "PARAMETER" | "ID_PARAMETER" => value_constraints(statement, 4, data_type),
        _ => ValueConstraints::default(),
    };
    let id_value = if statement.keyword == "ID_ITEM" {
        statement.arguments.get(4).cloned()
    } else if statement.keyword == "ID_PARAMETER" {
        let index = if matches!(data_type, DataType::String | DataType::Block) {
            4
        } else {
            6
        };
        statement.arguments.get(index).cloned()
    } else {
        None
    };
    if statement.keyword.starts_with("ID_") && data_type == DataType::Derived {
        return Err(diagnostic(
            "DERIVED data type is not valid for identifiers",
            statement.location.clone(),
        ));
    }
    if statement.keyword.starts_with("ID_") && id_value.is_none() {
        return Err(diagnostic(
            "identifier item is missing its ID value",
            statement.location.clone(),
        ));
    }

    Ok(ItemDefinition {
        name: name.clone(),
        id_value,
        bit_offset,
        bit_size,
        data_type,
        byte_order: None,
        kind,
        array_size_bits,
        array_length,
        constraints,
        description,
        location: statement.location.clone(),
        origin: ModelOrigin::Source,
        source_statements: vec![statement.clone()],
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
    let array_size_bits = if matches!(kind, ItemKind::ArrayItem | ItemKind::ArrayParameter) {
        Some(parse_array_size(statement, 3, bit_size)?)
    } else {
        None
    };
    let array_length = array_size_bits
        .filter(|size| *size > 0)
        .map(|size| size / bit_size as i64);
    let description_index = match statement.keyword.as_str() {
        "APPEND_ID_ITEM" | "APPEND_ARRAY_ITEM" | "APPEND_ARRAY_PARAMETER" => 4,
        "APPEND_PARAMETER" | "APPEND_ID_PARAMETER"
            if matches!(data_type, DataType::Uint | DataType::Int | DataType::Float) =>
        {
            6
        }
        "APPEND_PARAMETER" | "APPEND_ID_PARAMETER" => 4,
        _ => 3,
    };
    let description = statement.arguments.get(description_index).cloned();
    let constraints = match statement.keyword.as_str() {
        "APPEND_PARAMETER" | "APPEND_ID_PARAMETER" => value_constraints(statement, 3, data_type),
        _ => ValueConstraints::default(),
    };
    let id_value = if statement.keyword == "APPEND_ID_ITEM" {
        statement.arguments.get(3).cloned()
    } else if statement.keyword == "APPEND_ID_PARAMETER" {
        let index = if matches!(data_type, DataType::String | DataType::Block) {
            3
        } else {
            5
        };
        statement.arguments.get(index).cloned()
    } else {
        None
    };
    if statement.keyword.contains("ID_") && data_type == DataType::Derived {
        return Err(diagnostic(
            "DERIVED data type is not valid for identifiers",
            statement.location.clone(),
        ));
    }
    if statement.keyword.contains("ID_") && id_value.is_none() {
        return Err(diagnostic(
            "identifier item is missing its ID value",
            statement.location.clone(),
        ));
    }

    Ok(ItemDefinition {
        name: name.clone(),
        id_value,
        bit_offset: i64::try_from(next_offset).map_err(|_| {
            diagnostic(
                "item bit offset exceeds the supported range",
                statement.location.clone(),
            )
        })?,
        bit_size,
        data_type,
        byte_order: None,
        kind,
        array_size_bits,
        array_length,
        constraints,
        description,
        location: statement.location.clone(),
        origin: ModelOrigin::Source,
        source_statements: vec![statement.clone()],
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
    })
}

fn parse_array_size(
    statement: &cosmos_config::ConfigStatement,
    total_bits_index: usize,
    item_bit_size: usize,
) -> Result<i64, Diagnostic> {
    let total_bits = parse_offset(
        statement.arguments.get(total_bits_index).ok_or_else(|| {
            diagnostic(
                "array item is missing its total bit size",
                statement.location.clone(),
            )
        })?,
        &statement.location,
    )?;
    let item_bit_size = i64::try_from(item_bit_size).map_err(|_| {
        diagnostic(
            "array item bit size exceeds the supported range",
            statement.location.clone(),
        )
    })?;
    if item_bit_size == 0 {
        return Err(diagnostic(
            "array item bit size must be greater than zero",
            statement.location.clone(),
        ));
    }
    Ok(total_bits)
}

fn value_constraints(
    statement: &cosmos_config::ConfigStatement,
    start: usize,
    data_type: DataType,
) -> ValueConstraints {
    if matches!(data_type, DataType::Uint | DataType::Int | DataType::Float) {
        ValueConstraints {
            minimum: statement.arguments.get(start).cloned(),
            minimum_location: statement
                .arguments
                .get(start)
                .map(|_| statement.location.clone()),
            maximum: statement.arguments.get(start + 1).cloned(),
            maximum_location: statement
                .arguments
                .get(start + 1)
                .map(|_| statement.location.clone()),
            default_value: statement.arguments.get(start + 2).cloned(),
            default_value_location: statement
                .arguments
                .get(start + 2)
                .map(|_| statement.location.clone()),
            default_value_quoted: statement.quoted_arguments.get(start + 2) == Some(&true),
        }
    } else {
        ValueConstraints {
            minimum: None,
            minimum_location: None,
            maximum: None,
            maximum_location: None,
            default_value: statement.arguments.get(start).cloned(),
            default_value_location: statement
                .arguments
                .get(start)
                .map(|_| statement.location.clone()),
            default_value_quoted: statement.quoted_arguments.get(start) == Some(&true),
        }
    }
}

fn parse_integer_literal(value: &str) -> Option<i128> {
    if let Ok(integer) = value.parse::<i128>() {
        return Some(integer);
    }
    let (negative, unsigned) = value
        .strip_prefix('-')
        .map_or((false, value), |value| (true, value));
    let hex = unsigned
        .strip_prefix("0x")
        .or_else(|| unsigned.strip_prefix("0X"))?;
    let magnitude = u128::from_str_radix(hex, 16).ok()?;
    if negative && magnitude > 0 {
        Some(-1 - i128::try_from(magnitude - 1).ok()?)
    } else {
        i128::try_from(magnitude).ok()
    }
}

fn parse_limits_persistence(value: &str) -> Option<i128> {
    let value = value.trim();
    let (negative, value) = match value.as_bytes().first() {
        Some(b'-') => (true, &value[1..]),
        Some(b'+') => (false, &value[1..]),
        _ => (false, value),
    };
    let (radix, digits) = if let Some(value) = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
    {
        (16, value)
    } else if let Some(value) = value
        .strip_prefix("0b")
        .or_else(|| value.strip_prefix("0B"))
    {
        (2, value)
    } else if let Some(value) = value
        .strip_prefix("0o")
        .or_else(|| value.strip_prefix("0O"))
    {
        (8, value)
    } else if let Some(value) = value
        .strip_prefix("0d")
        .or_else(|| value.strip_prefix("0D"))
    {
        (10, value)
    } else if value.len() > 1 && value.starts_with('0') {
        (8, value)
    } else {
        (10, value)
    };
    let mut magnitude = 0u128;
    let mut previous_digit = false;
    let mut has_digit = false;
    for character in digits.chars() {
        if character == '_' && previous_digit {
            previous_digit = false;
            continue;
        }
        let digit = character.to_digit(radix)?;
        magnitude = magnitude
            .checked_mul(u128::from(radix))?
            .checked_add(u128::from(digit))?;
        previous_digit = true;
        has_digit = true;
    }
    if !has_digit || !previous_digit {
        return None;
    }
    if negative && magnitude > 0 {
        Some(-1 - i128::try_from(magnitude - 1).ok()?)
    } else {
        i128::try_from(magnitude).ok()
    }
}

fn parse_limits_threshold(value: &str) -> Option<(String, f64)> {
    let value = value.trim_matches(|character: char| character.is_ascii_whitespace());
    let bytes = value.as_bytes();
    let unsigned = value.strip_prefix(['+', '-']).unwrap_or(value);
    let hexadecimal = unsigned.starts_with("0x") || unsigned.starts_with("0X");
    let fraction = value.find('.');
    let exponent = hexadecimal.then(|| value.find(['p', 'P'])).flatten();
    for (index, byte) in bytes.iter().enumerate() {
        if *byte == b'_'
            && (index == 0
                || !bytes[index - 1].is_ascii_digit()
                || !bytes.get(index + 1).is_some_and(u8::is_ascii_digit)
                || (hexadecimal
                    && fraction.is_some_and(|start| {
                        index > start && exponent.map_or(true, |end| index < end)
                    })))
        {
            return None;
        }
        if *byte == b'.'
            && !bytes.get(index + 1).is_some_and(|digit| {
                if hexadecimal {
                    digit.is_ascii_hexdigit()
                } else {
                    digit.is_ascii_digit()
                }
            })
        {
            return None;
        }
    }
    let normalized = value.replace('_', "");
    let number = if hexadecimal {
        const BINARY: u128 = lexical_core::NumberFormatBuilder::new()
            .mantissa_radix(2)
            .exponent_base(std::num::NonZeroU8::new(2))
            .exponent_radix(std::num::NonZeroU8::new(10))
            .required_integer_digits(true)
            .required_fraction_digits(true)
            .no_special(true)
            .build_strict();
        const OPTIONS: lexical_core::ParseFloatOptions = lexical_core::ParseFloatOptions::builder()
            .exponent(b'p')
            .build_strict();
        if fraction.is_some() && exponent.is_none() {
            return None;
        }
        let (sign, unsigned) = match normalized.as_bytes().first() {
            Some(b'-') => ("-", &normalized[1..]),
            Some(b'+') => ("+", &normalized[1..]),
            _ => ("", normalized.as_str()),
        };
        let contents = unsigned.get(2..)?;
        let (mantissa, exponent) = contents.find(['p', 'P']).map_or((contents, None), |index| {
            (&contents[..index], Some(&contents[index + 1..]))
        });
        if mantissa.starts_with('.') || mantissa.matches('.').count() > 1 {
            return None;
        }
        // Binary digits preserve the exact hexadecimal significand for correctly rounded parsing.
        let mut input = sign.to_string();
        let mut nonzero = false;
        let mut digits = 0usize;
        for character in mantissa.chars() {
            if character == '.' {
                input.push('.');
            } else {
                let digit = character.to_digit(16)?;
                digits += 1;
                nonzero |= digit != 0;
                for bit in (0..4).rev() {
                    input.push(if digit & (1 << bit) == 0 { '0' } else { '1' });
                }
            }
        }
        if let Some(exponent) = exponent {
            let digits = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
            if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            input.push('p');
            input.push_str(exponent);
        }
        if digits == 0 {
            return None;
        }
        if nonzero {
            lexical_core::parse_with_options::<f64, BINARY>(input.as_bytes(), &OPTIONS).ok()?
        } else if sign == "-" {
            -0.0
        } else {
            0.0
        }
    } else {
        normalized.parse::<f64>().ok()?
    };
    if !number.is_finite() {
        return None;
    }
    Some((
        if hexadecimal {
            number.to_string()
        } else {
            normalized
        },
        number,
    ))
}

fn parse_item_metadata(
    item: &mut ItemDefinition,
    packet_kind: PacketKind,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let declaration_count = usize::from(item.origin != ModelOrigin::ReservedTelemetryItem);
    for statement in item.source_statements.iter().skip(declaration_count) {
        let invalid = |message: String| diagnostic(message, statement.location.clone());
        match statement.keyword.as_str() {
            "STATE" => {
                if !item.limits.is_empty() {
                    diagnostics.push(invalid("items with LIMITS cannot define STATE".to_string()));
                    continue;
                }
                if statement.arguments.len() < 2 {
                    diagnostics.push(invalid("STATE requires a name and value".to_string()));
                    continue;
                }
                let hazardous = statement
                    .arguments
                    .iter()
                    .any(|argument| argument == "HAZARDOUS");
                let color = statement
                    .arguments
                    .get(2)
                    .filter(|value| value.as_str() != "HAZARDOUS")
                    .cloned();
                let description =
                    hazardous.then(|| statement.arguments.get(3).cloned().unwrap_or_default());
                item.states.push(StateDefinition {
                    name: statement.arguments[0].clone(),
                    value: statement.arguments[1].clone(),
                    color,
                    hazardous,
                    description,
                    location: statement.location.clone(),
                });
            }
            "LIMITS" => {
                if !item.states.is_empty() {
                    diagnostics.push(invalid("items with STATE cannot define LIMITS".to_string()));
                    continue;
                }
                if packet_kind != PacketKind::Telemetry {
                    diagnostics.push(invalid(
                        "LIMITS only applies to telemetry items".to_string(),
                    ));
                    continue;
                }
                if statement.arguments.len() < 4 {
                    diagnostics.push(invalid(
                        "LIMITS requires a name, persistence, enabled flag, and thresholds"
                            .to_string(),
                    ));
                    continue;
                }
                let thresholds = &statement.arguments[3..];
                let enabled = statement.arguments[2].to_ascii_uppercase();
                let persistence = parse_limits_persistence(&statement.arguments[1]);
                let values = thresholds
                    .iter()
                    .map(|threshold| parse_limits_threshold(threshold))
                    .collect::<Option<Vec<_>>>();
                if !matches!(thresholds.len(), 4 | 6)
                    || values.is_none()
                    || persistence.is_none()
                    || !matches!(enabled.as_str(), "ENABLED" | "DISABLED")
                {
                    diagnostics.push(invalid(
                        "LIMITS has invalid persistence, enable state, or thresholds".to_string(),
                    ));
                    continue;
                }
                let values = values.expect("validated threshold values");
                if values[0].1 > values[1].1
                    || values[1].1 >= values[2].1
                    || values[2].1 > values[3].1
                {
                    diagnostics.push(invalid(
                        "LIMITS yellow thresholds must be ordered within red thresholds"
                            .to_string(),
                    ));
                    continue;
                }
                if values.len() == 6
                    && (values[1].1 > values[4].1
                        || values[4].1 >= values[5].1
                        || values[5].1 > values[2].1)
                {
                    diagnostics.push(invalid(
                        "LIMITS green thresholds must be ordered within yellow thresholds"
                            .to_string(),
                    ));
                    continue;
                }
                let name = statement.arguments[0].to_ascii_uppercase();
                if name != "DEFAULT" && !item.limits.iter().any(|limits| limits.name == "DEFAULT") {
                    diagnostics.push(invalid(
                        "DEFAULT limits set must be defined first".to_string(),
                    ));
                    continue;
                }
                item.limits.push(LimitSetDefinition {
                    name,
                    persistence: persistence.expect("validated persistence").to_string(),
                    enabled,
                    thresholds: values.into_iter().map(|(value, _)| value).collect(),
                    location: statement.location.clone(),
                });
            }
            "LIMITS_RESPONSE" => {
                if packet_kind != PacketKind::Telemetry {
                    diagnostics.push(invalid(
                        "LIMITS_RESPONSE only applies to telemetry items".to_string(),
                    ));
                    continue;
                }
                let Some(class_name) = statement.arguments.first().filter(|name| !name.is_empty())
                else {
                    diagnostics.push(invalid(
                        "LIMITS_RESPONSE requires a response class".to_string(),
                    ));
                    continue;
                };
                item.limits_response = Some(LimitsResponseDefinition {
                    class_name: class_name.clone(),
                    arguments: statement.arguments.iter().skip(1).cloned().collect(),
                    location: statement.location.clone(),
                });
            }
            "UNITS" => {
                if statement.arguments.len() != 2 {
                    diagnostics.push(invalid(
                        "UNITS requires a name and abbreviation".to_string(),
                    ));
                    continue;
                }
                item.units = Some(Units {
                    name: statement.arguments[0].clone(),
                    abbreviation: statement.arguments[1].clone(),
                    location: statement.location.clone(),
                });
            }
            "FORMAT_STRING" => {
                if statement.arguments.len() != 1 {
                    diagnostics.push(invalid(
                        "FORMAT_STRING requires one format argument".to_string(),
                    ));
                    continue;
                }
                item.format_string = statement.arguments.first().cloned();
            }
            "MINIMUM_VALUE" | "MAXIMUM_VALUE" | "DEFAULT_VALUE" => {
                if statement.arguments.len() != 1 {
                    diagnostics.push(invalid(format!("{} requires one value", statement.keyword)));
                    continue;
                }
                if packet_kind != PacketKind::Command {
                    diagnostics.push(invalid(format!(
                        "{} only applies to command parameters",
                        statement.keyword
                    )));
                    continue;
                }
                let value = statement.arguments[0].clone();
                match statement.keyword.as_str() {
                    "MINIMUM_VALUE" => {
                        item.constraints.minimum = Some(value);
                        item.constraints.minimum_location = Some(statement.location.clone());
                    }
                    "MAXIMUM_VALUE" => {
                        item.constraints.maximum = Some(value);
                        item.constraints.maximum_location = Some(statement.location.clone());
                    }
                    _ => {
                        item.constraints.default_value = Some(value);
                        item.constraints.default_value_location = Some(statement.location.clone());
                        item.constraints.default_value_quoted =
                            statement.quoted_arguments.first() == Some(&true);
                    }
                }
            }
            "DESCRIPTION" => {
                if statement.arguments.len() != 1 {
                    diagnostics.push(invalid("DESCRIPTION requires one value".to_string()));
                    continue;
                }
                item.description = Some(statement.arguments[0].clone());
            }
            "META" => {
                if statement.arguments.is_empty() {
                    diagnostics.push(invalid("META requires a name".to_string()));
                    continue;
                }
                item.metadata.insert(
                    statement.arguments[0].to_uppercase(),
                    statement.arguments.iter().skip(1).cloned().collect(),
                );
            }
            "REQUIRED" | "OVERLAP" => {
                if !statement.arguments.is_empty() {
                    diagnostics.push(invalid(format!(
                        "{} does not accept parameters",
                        statement.keyword
                    )));
                    continue;
                }
                match statement.keyword.as_str() {
                    "REQUIRED" if packet_kind == PacketKind::Command => item.required = true,
                    "REQUIRED" => diagnostics.push(invalid(
                        "REQUIRED only applies to command parameters".to_string(),
                    )),
                    "OVERLAP" => item.overlap = true,
                    _ => unreachable!(),
                }
            }
            "OVERFLOW" => {
                if statement.arguments.len() != 1 {
                    diagnostics.push(invalid("OVERFLOW requires one value".to_string()));
                    continue;
                }
                let value = statement.arguments[0].to_uppercase();
                if !matches!(
                    value.as_str(),
                    "ERROR" | "ERROR_ALLOW_HEX" | "TRUNCATE" | "SATURATE"
                ) {
                    diagnostics.push(invalid(format!("unsupported OVERFLOW mode '{value}'")));
                    continue;
                }
                item.overflow = Some(value);
            }
            "POLY_READ_CONVERSION" | "POLY_WRITE_CONVERSION" => {
                let coefficients: Result<Vec<f64>, _> = statement
                    .arguments
                    .iter()
                    .map(|value| value.parse::<f64>())
                    .collect();
                let Ok(coefficients) = coefficients else {
                    diagnostics.push(invalid(format!(
                        "{} contains a non-numeric coefficient",
                        statement.keyword
                    )));
                    continue;
                };
                if coefficients.is_empty() || coefficients.iter().any(|value| !value.is_finite()) {
                    diagnostics.push(invalid(format!(
                        "{} requires finite coefficients",
                        statement.keyword
                    )));
                    continue;
                }
                let conversion = if statement.keyword == "POLY_READ_CONVERSION" {
                    ConversionDefinition::PolynomialRead {
                        coefficients,
                        location: statement.location.clone(),
                    }
                } else {
                    ConversionDefinition::PolynomialWrite {
                        coefficients,
                        location: statement.location.clone(),
                    }
                };
                item.conversions.push(conversion);
            }
            "READ_CONVERSION" | "WRITE_CONVERSION" => {
                let Some(name) = statement.arguments.first() else {
                    diagnostics.push(invalid(format!(
                        "{} requires a conversion name",
                        statement.keyword
                    )));
                    continue;
                };
                let arguments = statement.arguments.iter().skip(1).cloned().collect();
                let conversion = if statement.keyword == "READ_CONVERSION" {
                    ConversionDefinition::NamedRead {
                        name: name.clone(),
                        arguments,
                        location: statement.location.clone(),
                    }
                } else {
                    ConversionDefinition::NamedWrite {
                        name: name.clone(),
                        arguments,
                        location: statement.location.clone(),
                    }
                };
                item.conversions.push(conversion);
            }
            "SEG_POLY_READ_CONVERSION" | "SEG_POLY_WRITE_CONVERSION" => {
                if statement.arguments.len() < 2 {
                    diagnostics.push(invalid(format!(
                        "{} requires at least two arguments",
                        statement.keyword
                    )));
                    continue;
                }
                let arguments = statement.arguments.clone();
                let conversion = if statement.keyword == "SEG_POLY_READ_CONVERSION" {
                    ConversionDefinition::SegmentedRead {
                        arguments,
                        location: statement.location.clone(),
                    }
                } else {
                    ConversionDefinition::SegmentedWrite {
                        arguments,
                        location: statement.location.clone(),
                    }
                };
                item.conversions.push(conversion);
            }
            _ => {}
        }
    }
}

pub fn resolve_numeric_constraint(
    value: &str,
    data_type: DataType,
    bit_size: usize,
) -> Result<NumericConstraint, String> {
    fn integer_limit(signed: bool, bits: usize, maximum: bool) -> Option<i128> {
        if signed {
            if !(1..=128).contains(&bits) {
                return None;
            }
            let minimum = i128::MIN >> (128 - bits);
            Some(if maximum { -(minimum + 1) } else { minimum })
        } else {
            if bits > 127 {
                return None;
            }
            Some(if maximum {
                i128::MAX >> (127 - bits)
            } else {
                0
            })
        }
    }

    let uppercase = value.to_ascii_uppercase();
    let symbol = uppercase.as_str();
    let resolved = if symbol == "MIN" || symbol == "MAX" {
        let maximum = symbol == "MAX";
        match data_type {
            DataType::Uint | DataType::Int => NumericConstraint::Integer(
                integer_limit(data_type == DataType::Int, bit_size, maximum)
                    .ok_or_else(|| format!("unsupported bit size {bit_size} for {symbol}"))?,
            ),
            DataType::Float => {
                let limit = match bit_size {
                    32 => 3.402823e38,
                    64 => f64::MAX,
                    _ => return Err(format!("invalid FLOAT bit size {bit_size} for {symbol}")),
                };
                NumericConstraint::Float(if maximum { limit } else { -limit })
            }
            _ => return Err(format!("{symbol} requires a numeric data type")),
        }
    } else if symbol == "POS_INFINITY" || symbol == "NEG_INFINITY" {
        NumericConstraint::Float(if symbol == "POS_INFINITY" {
            f64::INFINITY
        } else {
            f64::NEG_INFINITY
        })
    } else if let Some((direction, suffix)) = symbol.split_once('_') {
        let maximum = match direction {
            "MIN" => false,
            "MAX" => true,
            _ => return Err(format!("unknown numeric constraint '{value}'")),
        };
        match suffix {
            "FLOAT32" => NumericConstraint::Float(if maximum { 3.402823e38 } else { -3.402823e38 }),
            "FLOAT64" => NumericConstraint::Float(if maximum { f64::MAX } else { -f64::MAX }),
            _ => {
                let (signed, width) = if let Some(width) = suffix.strip_prefix("UINT") {
                    (false, width)
                } else if let Some(width) = suffix.strip_prefix("INT") {
                    (true, width)
                } else {
                    return Err(format!("unknown numeric constraint '{value}'"));
                };
                let bits = width
                    .parse::<usize>()
                    .ok()
                    .filter(|bits| matches!(bits, 8 | 16 | 32 | 64) && width == bits.to_string())
                    .ok_or_else(|| format!("unknown numeric constraint '{value}'"))?;
                NumericConstraint::Integer(
                    integer_limit(signed, bits, maximum).expect("known width"),
                )
            }
        }
    } else {
        match data_type {
            DataType::Uint | DataType::Int => NumericConstraint::Integer(
                parse_integer_literal(value)
                    .ok_or_else(|| format!("'{value}' is not an integer constraint"))?,
            ),
            DataType::Float => NumericConstraint::Float(
                value
                    .parse::<f64>()
                    .map_err(|_| format!("'{value}' is not a floating-point constraint"))?,
            ),
            _ => return Err("numeric constraint requires a numeric data type".to_string()),
        }
    };

    match (data_type, resolved) {
        (DataType::Uint, NumericConstraint::Integer(number)) if number < 0 => {
            Err(format!("'{value}' is negative for an unsigned item"))
        }
        (DataType::Uint | DataType::Int, NumericConstraint::Integer(number)) => {
            Ok(NumericConstraint::Integer(number))
        }
        (DataType::Float, NumericConstraint::Integer(number)) => {
            Ok(NumericConstraint::Float(number as f64))
        }
        (DataType::Float, NumericConstraint::Float(number))
            if number.is_finite() || matches!(symbol, "POS_INFINITY" | "NEG_INFINITY") =>
        {
            Ok(NumericConstraint::Float(number))
        }
        _ => Err(format!("'{value}' is not valid for the item data type")),
    }
}

fn validate_constraints(item: &ItemDefinition) -> Result<(), (String, SourceLocation)> {
    if !matches!(
        item.data_type,
        DataType::Uint | DataType::Int | DataType::Float
    ) {
        return Ok(());
    }
    let location = |locations: &[Option<&SourceLocation>]| {
        item.source_statements
            .iter()
            .rev()
            .find(|statement| {
                locations
                    .iter()
                    .flatten()
                    .any(|location| **location == statement.location)
            })
            .map(|statement| statement.location.clone())
            .or_else(|| {
                locations
                    .iter()
                    .flatten()
                    .next()
                    .map(|value| (*value).clone())
            })
            .unwrap_or_else(|| item.location.clone())
    };
    let minimum_location = item.constraints.minimum_location.as_ref();
    let maximum_location = item.constraints.maximum_location.as_ref();
    let default_location = item.constraints.default_value_location.as_ref();
    let parse = |value: &str, source: Option<&SourceLocation>| {
        resolve_numeric_constraint(value, item.data_type, item.bit_size)
            .map_err(|message| (message, location(&[source])))
    };

    let minimum = item
        .constraints
        .minimum
        .as_deref()
        .map(|value| parse(value, minimum_location))
        .transpose()?;
    let maximum = item
        .constraints
        .maximum
        .as_deref()
        .map(|value| parse(value, maximum_location))
        .transpose()?;
    let default = item
        .constraints
        .default_value
        .as_deref()
        .map(|value| parse(value, default_location))
        .transpose()?;

    if let (Some(minimum), Some(maximum)) = (minimum, maximum) {
        let reversed = match (minimum, maximum) {
            (NumericConstraint::Integer(minimum), NumericConstraint::Integer(maximum)) => {
                minimum > maximum
            }
            (NumericConstraint::Float(minimum), NumericConstraint::Float(maximum)) => {
                minimum > maximum
            }
            _ => unreachable!("constraints use the item data type"),
        };
        if reversed {
            return Err((
                "minimum constraint exceeds maximum constraint".to_string(),
                location(&[minimum_location, maximum_location]),
            ));
        }
    }
    if default.is_some_and(|value| match value {
        NumericConstraint::Integer(value) => {
            minimum.is_some_and(|min| matches!(min, NumericConstraint::Integer(n) if value < n))
                || maximum
                    .is_some_and(|max| matches!(max, NumericConstraint::Integer(n) if value > n))
        }
        NumericConstraint::Float(value) => {
            minimum.is_some_and(|min| matches!(min, NumericConstraint::Float(n) if value < n))
                || maximum
                    .is_some_and(|max| matches!(max, NumericConstraint::Float(n) if value > n))
        }
    }) {
        return Err((
            "default value is outside the minimum/maximum constraints".to_string(),
            location(&[minimum_location, maximum_location, default_location]),
        ));
    }

    Ok(())
}

fn storage_size(item: &ItemDefinition) -> usize {
    match item.array_size_bits {
        Some(size) if size > 0 => size as usize,
        Some(_) => 0,
        None => item.bit_size,
    }
}

fn update_packet_length(packet: &mut PacketDefinition) -> Option<()> {
    let mut positive = 0usize;
    let mut negative = 0usize;
    for item in &packet.items {
        if item.bit_offset < 0 {
            negative = negative.max(usize::try_from(item.bit_offset.unsigned_abs()).ok()?);
        } else {
            let offset = usize::try_from(item.bit_offset).ok()?;
            positive = positive.max(offset.checked_add(storage_size(item))?);
        }
    }
    packet.length_bits = positive.checked_add(negative)?;
    Some(())
}

fn expand_macro_append(
    packet: &mut PacketDefinition,
    macro_append: MacroAppend,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let items: Vec<(usize, ItemDefinition)> = packet
        .items
        .iter()
        .enumerate()
        .skip(macro_append.item_start)
        .filter(|(_, item)| {
            item.source_statements
                .first()
                .is_some_and(|statement| statement.keyword.contains("APPEND"))
        })
        .map(|(index, item)| (index, item.clone()))
        .collect();
    if items.is_empty() {
        diagnostics.push(diagnostic(
            "No items appended in MACRO_APPEND list",
            macro_append.location,
        ));
        return;
    }

    let first_index = macro_append.indices[0];
    for (item_index, item) in &items {
        packet.items[*item_index].name =
            format_macro_name(&macro_append.format, &item.name, first_index);
    }
    for index in macro_append.indices.into_iter().skip(1) {
        for (_, original) in &items {
            let mut item = original.clone();
            item.name = format_macro_name(&macro_append.format, &original.name, index);
            let Ok(bit_offset) = i64::try_from(packet.length_bits) else {
                diagnostics.push(diagnostic(
                    "packet length exceeds the supported range during macro expansion",
                    macro_append.location,
                ));
                return;
            };
            item.bit_offset = bit_offset;
            let Some(length_bits) = packet.length_bits.checked_add(storage_size(&item)) else {
                diagnostics.push(diagnostic(
                    "packet length overflow during macro expansion",
                    macro_append.location,
                ));
                return;
            };
            packet.length_bits = length_bits;
            packet.items.push(item);
        }
    }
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
            | "WRITE_CONVERSION"
            | "POLY_READ_CONVERSION"
            | "POLY_WRITE_CONVERSION"
            | "SEG_POLY_READ_CONVERSION"
            | "SEG_POLY_WRITE_CONVERSION"
            | "GENERIC_WRITE_CONVERSION_START"
            | "GENERIC_WRITE_CONVERSION_END"
            | "GENERIC_READ_CONVERSION_START"
            | "GENERIC_READ_CONVERSION_END"
            | "MINIMUM_VALUE"
            | "MAXIMUM_VALUE"
            | "REQUIRED"
            | "OVERFLOW"
            | "OVERLAP"
            | "META"
            | "SELECT_ITEM"
            | "SELECT_PARAMETER"
            | "DELETE_ITEM"
            | "DELETE_PARAMETER"
            | "DEFAULT_VALUE"
            | "DESCRIPTION"
    )
}

fn is_packet_modifier(keyword: &str) -> bool {
    matches!(
        keyword,
        "ALLOW_SHORT" | "HAZARDOUS" | "PROCESSOR" | "DISABLE_MESSAGES" | "HIDDEN" | "DISABLED"
    )
}

fn set_processor(packet: &mut PacketDefinition, statement: &cosmos_config::ConfigStatement) {
    let name = statement.arguments[0].to_ascii_uppercase();
    let processor = ProcessorDefinition {
        name: name.clone(),
        class_name: statement.arguments[1].clone(),
        arguments: statement.arguments.iter().skip(2).cloned().collect(),
        location: statement.location.clone(),
    };
    if let Some(existing) = packet.processors.iter_mut().find(|item| item.name == name) {
        *existing = processor;
    } else {
        packet.processors.push(processor);
    }
}

pub fn parse_packet_file(path: impl AsRef<Path>, source: &str) -> PacketParseResult {
    parse_packet_file_resolved(path, source, "")
}

pub fn parse_packet_file_resolved(
    path: impl AsRef<Path>,
    source: &str,
    target_name: &str,
) -> PacketParseResult {
    let path = path.as_ref();
    let expansion = expand_template(path, source, target_name, &HashMap::new(), &[]);
    let mut document = parse_document(path, &expansion.source.source);
    remap_document(&mut document, &expansion.source);
    let generic_blocks = std::mem::take(&mut document.generic_blocks);
    let mut result = PacketParseResult {
        packets: Vec::new(),
        overrides: Vec::new(),
        limits_group_statements: Vec::new(),
        diagnostics: expansion.diagnostics,
    };
    result.diagnostics.append(&mut document.diagnostics);
    let mut result = parse_packet_document(document, result);
    for block in generic_blocks {
        let item = result
            .packets
            .iter_mut()
            .flat_map(|packet| &mut packet.items)
            .find(|item| {
                item.source_statements.iter().any(|statement| {
                    statement.location == block.location
                        && matches!(
                            statement.keyword.as_str(),
                            "GENERIC_READ_CONVERSION_START" | "GENERIC_WRITE_CONVERSION_START"
                        )
                })
            });
        if let Some(item) = item {
            item.generic_conversions.push(block);
        } else if let Some(override_entry) = result.overrides.iter_mut().find(|entry| {
            entry.item.is_some()
                && entry.statement.location == block.location
                && matches!(
                    entry.statement.keyword.as_str(),
                    "GENERIC_READ_CONVERSION_START" | "GENERIC_WRITE_CONVERSION_START"
                )
        }) {
            override_entry.generic_block = Some(block);
        } else {
            result.diagnostics.push(diagnostic(
                "generic conversion block has no current item",
                block.location,
            ));
        }
    }
    result
}

fn discover_packet_files(
    directory: &Path,
    files: &mut Vec<PathBuf>,
    diagnostics: &mut Vec<Diagnostic>,
    optional: bool,
) {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(exception) if optional && exception.kind() == std::io::ErrorKind::NotFound => return,
        Err(exception) => {
            diagnostics.push(diagnostic(
                format!("cannot discover packet definitions: {exception}"),
                SourceLocation {
                    path: directory.to_path_buf(),
                    line: 1,
                    column: 1,
                },
            ));
            return;
        }
    };
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(exception) => {
                diagnostics.push(diagnostic(
                    format!("cannot discover packet definition: {exception}"),
                    SourceLocation {
                        path: directory.to_path_buf(),
                        line: 1,
                        column: 1,
                    },
                ));
                continue;
            }
        };
        let path = entry.path();
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let file_type = match entry.file_type() {
            Ok(file_type) => file_type,
            Err(exception) => {
                diagnostics.push(diagnostic(
                    format!("cannot inspect packet definition: {exception}"),
                    SourceLocation {
                        path,
                        line: 1,
                        column: 1,
                    },
                ));
                continue;
            }
        };
        let is_file = if file_type.is_symlink() {
            match fs::metadata(&path) {
                Ok(metadata) => metadata.is_file(),
                Err(exception) => {
                    diagnostics.push(diagnostic(
                        format!("cannot inspect packet definition: {exception}"),
                        SourceLocation {
                            path,
                            line: 1,
                            column: 1,
                        },
                    ));
                    continue;
                }
            }
        } else {
            file_type.is_file()
        };
        if file_type.is_dir() {
            discover_packet_files(&path, files, diagnostics, false);
        } else if is_file
            && match path.extension().and_then(|extension| extension.to_str()) {
                Some("txt") => !path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with('_')),
                Some("xtce") => true,
                _ => false,
            }
        {
            files.push(path);
        }
    }
}

pub fn load_project_model(root: impl AsRef<Path>) -> ProjectModelLoad {
    let loaded = load_project(root);
    let mut diagnostics = loaded.diagnostics;
    let Some(config) = loaded.project else {
        return ProjectModelLoad {
            project: None,
            diagnostics,
        };
    };

    let mut target_models = HashMap::new();
    let mut all_packets = Vec::new();
    let mut all_overrides = Vec::new();
    let mut group_statements = Vec::new();

    for name in &config.target_order {
        let target = &config.targets[name];
        let source_target = target.original_name.as_str();
        let cmd_tlm_directory = target.directory.join("cmd_tlm");
        let mut packet_files = Vec::new();

        packet_files.extend(
            target
                .statements
                .iter()
                .filter(|statement| matches!(statement.keyword.as_str(), "COMMANDS" | "TELEMETRY"))
                .flat_map(|statement| {
                    statement
                        .arguments
                        .iter()
                        .map(|file| cmd_tlm_directory.join(file))
                }),
        );

        if packet_files.is_empty() {
            discover_packet_files(
                &cmd_tlm_directory,
                &mut packet_files,
                &mut diagnostics,
                true,
            );
            packet_files.sort();
        }

        let mut target_packets = Vec::new();
        let mut target_overrides = Vec::new();
        for packet_file in packet_files {
            let is_xtce = packet_file
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("xtce"));
            match fs::read_to_string(&packet_file) {
                Ok(source) => {
                    let mut result = if is_xtce {
                        xtce::parse(&packet_file, &source, name)
                    } else {
                        parse_packet_file_resolved(&packet_file, &source, name)
                    };
                    for packet in &mut result.packets {
                        if packet.target == source_target {
                            packet.target = name.clone();
                        }
                    }
                    if source_target != name {
                        for override_entry in &mut result.overrides {
                            if override_entry.target == source_target {
                                override_entry.target = name.clone();
                            }
                        }
                    }
                    diagnostics.extend(result.diagnostics);
                    target_packets.extend(result.packets);
                    target_overrides.extend(result.overrides);
                    group_statements.extend(result.limits_group_statements);
                }
                Err(exception) => diagnostics.push(diagnostic(
                    format!(
                        "cannot read packet definition '{}': {exception}",
                        packet_file.display()
                    ),
                    SourceLocation {
                        path: packet_file,
                        line: 1,
                        column: 1,
                    },
                )),
            }
        }

        all_overrides.extend(target_overrides);
        all_packets.extend(target_packets.iter().cloned());
        target_models.insert(
            name.clone(),
            TargetModel {
                config: target.clone(),
                packets: target_packets,
            },
        );
    }

    for packet in &mut all_packets {
        if packet.kind == PacketKind::Telemetry {
            add_reserved_telemetry_items(packet);
        }
    }
    apply_packet_overrides(&mut all_packets, all_overrides, &mut diagnostics);
    setup_system_meta(
        &mut all_packets,
        &mut diagnostics,
        &SourceLocation {
            path: config.system.path.clone(),
            line: 1,
            column: 1,
        },
    );
    for (name, target) in &mut target_models {
        target.packets = all_packets
            .iter()
            .filter(|packet| packet.target == *name)
            .cloned()
            .collect();
    }

    let limits_groups = collect_limits_groups(group_statements, &mut diagnostics);
    validate_limits_groups(&limits_groups, &all_packets, &mut diagnostics);

    ProjectModelLoad {
        project: Some(ProjectModel {
            config,
            targets: target_models,
            packets: all_packets,
            limits_groups,
        }),
        diagnostics,
    }
}

const RESERVED_TELEMETRY_ITEMS: [(&str, &str, Option<&str>, &str); 5] = [
    (
        "PACKET_TIMESECONDS",
        "COSMOS Packet Time (UTC, Floating point, Unix epoch)",
        Some("%0.6f"),
        "PacketTimeSecondsConversion",
    ),
    (
        "PACKET_TIMEFORMATTED",
        "COSMOS Packet Time (Local time zone, Formatted string)",
        None,
        "PacketTimeFormattedConversion",
    ),
    (
        "RECEIVED_TIMESECONDS",
        "COSMOS Received Time (UTC, Floating point, Unix epoch)",
        Some("%0.6f"),
        "ReceivedTimeSecondsConversion",
    ),
    (
        "RECEIVED_TIMEFORMATTED",
        "COSMOS Received Time (Local time zone, Formatted string)",
        None,
        "ReceivedTimeFormattedConversion",
    ),
    (
        "RECEIVED_COUNT",
        "COSMOS packet received count",
        None,
        "ReceivedCountConversion",
    ),
];

fn add_reserved_telemetry_items(packet: &mut PacketDefinition) {
    let mut items = Vec::new();
    for (name, description, format, conversion) in RESERVED_TELEMETRY_ITEMS {
        if packet.items.iter().any(|item| item.name == name) {
            continue;
        }
        items.push(ItemDefinition {
            name: name.to_string(),
            id_value: None,
            bit_offset: 0,
            bit_size: 0,
            data_type: DataType::Derived,
            byte_order: None,
            kind: ItemKind::Item,
            array_size_bits: None,
            array_length: None,
            constraints: ValueConstraints::default(),
            description: Some(description.to_string()),
            location: packet.location.clone(),
            origin: ModelOrigin::ReservedTelemetryItem,
            source_statements: Vec::new(),
            states: Vec::new(),
            limits: Vec::new(),
            limits_response: None,
            conversions: vec![ConversionDefinition::NamedRead {
                name: conversion.to_string(),
                arguments: Vec::new(),
                location: packet.location.clone(),
            }],
            generic_conversions: Vec::new(),
            metadata: HashMap::new(),
            units: None,
            format_string: format.map(str::to_string),
            required: false,
            overflow: None,
            overlap: false,
        });
    }
    items.append(&mut packet.items);
    packet.items = items;
}

fn default_system_meta(location: &SourceLocation) -> PacketDefinition {
    let fields = [
        ("PKTID", 0, 8, DataType::Uint, "Packet Id"),
        ("CONFIG", 8, 256, DataType::String, "Configuration Name"),
        (
            "COSMOS_VERSION",
            264,
            240,
            DataType::String,
            "COSMOS Version",
        ),
        (
            "USER_VERSION",
            504,
            240,
            DataType::String,
            "User Project Version",
        ),
        ("RUBY_VERSION", 744, 240, DataType::String, "Ruby Version"),
    ];
    let items = fields
        .into_iter()
        .map(
            |(name, bit_offset, bit_size, data_type, description)| ItemDefinition {
                name: name.to_string(),
                id_value: (name == "PKTID").then(|| "1".to_string()),
                bit_offset,
                bit_size,
                data_type,
                byte_order: None,
                kind: ItemKind::Item,
                array_size_bits: None,
                array_length: None,
                constraints: ValueConstraints::default(),
                description: Some(description.to_string()),
                location: location.clone(),
                origin: ModelOrigin::SystemMetaTelemetry,
                source_statements: Vec::new(),
                states: Vec::new(),
                limits: Vec::new(),
                limits_response: None,
                conversions: Vec::new(),
                generic_conversions: Vec::new(),
                metadata: HashMap::from([("READ_ONLY".to_string(), Vec::new())]),
                units: None,
                format_string: None,
                required: false,
                overflow: None,
                overlap: false,
            },
        )
        .collect();
    let mut packet = PacketDefinition {
        target: "SYSTEM".to_string(),
        name: "META".to_string(),
        kind: PacketKind::Telemetry,
        byte_order: ByteOrder::BigEndian,
        description: None,
        items,
        length_bits: 984,
        location: location.clone(),
        origin: ModelOrigin::SystemMetaTelemetry,
        source_statements: Vec::new(),
        processors: Vec::new(),
        allow_short: false,
        disabled: false,
        disable_messages: false,
        hidden: false,
        hazardous_description: None,
        metadata: HashMap::new(),
    };
    add_reserved_telemetry_items(&mut packet);
    packet
}

fn setup_system_meta(
    packets: &mut Vec<PacketDefinition>,
    diagnostics: &mut Vec<Diagnostic>,
    configuration_location: &SourceLocation,
) {
    let conflict = packets.iter().find(|packet| {
        packet.kind == PacketKind::Command && packet.target == "SYSTEM" && packet.name == "META"
    });
    let telemetry = packets.iter().find(|packet| {
        packet.kind == PacketKind::Telemetry && packet.target == "SYSTEM" && packet.name == "META"
    });
    let invalid = if let Some(command) = conflict {
        Some((
            "COMMAND SYSTEM META is reserved for the generated command".to_string(),
            command.location.clone(),
        ))
    } else if let Some(telemetry) = telemetry {
        [
            ("PKTID", 0, 8),
            ("CONFIG", 8, 256),
            ("COSMOS_VERSION", 264, 240),
            ("USER_VERSION", 504, 240),
            ("RUBY_VERSION", 744, 240),
        ]
        .into_iter()
        .find_map(|(name, offset, size)| {
            match telemetry.items.iter().find(|item| item.name == name) {
                Some(item) if item.bit_offset == offset && item.bit_size == size => None,
                Some(item) => Some((
                    format!("SYSTEM META item '{name}' has an invalid offset or size"),
                    item.location.clone(),
                )),
                None => Some((
                    format!("SYSTEM META is missing item '{name}'"),
                    telemetry.location.clone(),
                )),
            }
        })
    } else {
        Some((
            "TELEMETRY SYSTEM META is missing".to_string(),
            configuration_location.clone(),
        ))
    };
    if let Some((message, location)) = invalid {
        diagnostics.push(diagnostic(
            format!("{message}; using default SYSTEM META"),
            location.clone(),
        ));
        packets.retain(|packet| packet.target != "SYSTEM" || packet.name != "META");
        packets.push(default_system_meta(&location));
    }
    let telemetry = packets
        .iter()
        .find(|packet| {
            packet.kind == PacketKind::Telemetry
                && packet.target == "SYSTEM"
                && packet.name == "META"
        })
        .expect("SYSTEM META telemetry was validated or generated");
    let mut command = telemetry.clone();
    command.kind = PacketKind::Command;
    command.description = None;
    command.origin = ModelOrigin::SystemMetaCommand;
    command.byte_order = ByteOrder::BigEndian;
    command.source_statements.clear();
    command.processors.clear();
    command.metadata.clear();
    command.allow_short = false;
    command.disabled = true;
    command.disable_messages = false;
    command.hidden = false;
    command.hazardous_description = None;
    command.items.retain(|item| {
        !RESERVED_TELEMETRY_ITEMS
            .iter()
            .any(|(name, _, _, _)| item.name == *name)
    });
    for item in &mut command.items {
        item.kind = match item.kind {
            ItemKind::ArrayItem => ItemKind::ArrayParameter,
            ItemKind::Item => ItemKind::Parameter,
            kind => kind,
        };
    }
    if update_packet_length(&mut command).is_none() {
        diagnostics.push(diagnostic(
            "generated SYSTEM META command length exceeds the supported range",
            command.location.clone(),
        ));
    }
    packets.push(command);
}

fn validate_limits_groups(
    groups: &[LimitsGroup],
    packets: &[PacketDefinition],
    diagnostics: &mut Vec<Diagnostic>,
) {
    for group in groups {
        for item in &group.items {
            let exists = packets.iter().any(|packet| {
                packet.kind == PacketKind::Telemetry
                    && packet.target == item.target
                    && packet.name == item.packet
                    && packet
                        .items
                        .iter()
                        .any(|definition| definition.name == item.item)
            });
            if !exists {
                diagnostics.push(diagnostic(
                    format!(
                        "limits group '{}' references unknown telemetry item '{} {} {}'",
                        group.name, item.target, item.packet, item.item
                    ),
                    item.location.clone(),
                ));
            }
        }
    }
}

#[cfg(test)]
fn parse_limits_groups(
    path: &Path,
    source: &str,
    diagnostics: &mut Vec<Diagnostic>,
) -> Vec<LimitsGroup> {
    let document = parse_document(path, source);
    diagnostics.extend(document.diagnostics);
    collect_limits_groups(document.statements, diagnostics)
}

fn collect_limits_groups(
    statements: Vec<cosmos_config::ConfigStatement>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Vec<LimitsGroup> {
    let mut groups: Vec<LimitsGroup> = Vec::new();
    let mut current_group = None;
    for statement in statements {
        match statement.keyword.as_str() {
            "LIMITS_GROUP" if statement.arguments.len() == 1 => {
                let name = statement.arguments[0].to_uppercase();
                let index = if let Some(index) = groups.iter().position(|group| group.name == name)
                {
                    index
                } else {
                    groups.push(LimitsGroup {
                        name,
                        items: Vec::new(),
                        location: statement.location,
                    });
                    groups.len() - 1
                };
                current_group = Some(index);
            }
            "LIMITS_GROUP_ITEM" if statement.arguments.len() == 3 => {
                let Some(index) = current_group else {
                    diagnostics.push(diagnostic(
                        "LIMITS_GROUP_ITEM has no preceding LIMITS_GROUP",
                        statement.location,
                    ));
                    continue;
                };
                groups[index].items.push(LimitsGroupItem {
                    target: statement.arguments[0].to_uppercase(),
                    packet: statement.arguments[1].to_uppercase(),
                    item: statement.arguments[2].to_uppercase(),
                    location: statement.location,
                });
            }
            "LIMITS_GROUP" | "LIMITS_GROUP_ITEM" => diagnostics.push(diagnostic(
                format!("invalid parameters for '{}'", statement.keyword),
                statement.location,
            )),
            _ => diagnostics.push(diagnostic(
                format!("unknown limits group keyword '{}'", statement.keyword),
                statement.location,
            )),
        }
    }

    groups
}

fn parse_packet_document(
    document: ConfigDocument,
    mut result: PacketParseResult,
) -> PacketParseResult {
    let mut packet_keys = HashSet::new();
    let mut selected_packet: Option<(String, String)> = None;
    let mut selected_item: Option<String> = None;
    let mut macro_append: Option<MacroAppend> = None;

    for statement in document.statements {
        match statement.keyword.as_str() {
            "LIMITS_GROUP" | "LIMITS_GROUP_ITEM" => {
                result.limits_group_statements.push(statement);
                continue;
            }
            "MACRO_APPEND_START" => {
                if macro_append.take().is_some() {
                    result.diagnostics.push(diagnostic(
                        "MACRO_APPEND_START cannot be nested",
                        statement.location.clone(),
                    ));
                }
                if statement.arguments.len() < 2 || statement.arguments.len() > 3 {
                    result.diagnostics.push(diagnostic(
                        "MACRO_APPEND_START requires first index, last index, and optional name format",
                        statement.location,
                    ));
                    continue;
                }
                let first = match parse_offset(&statement.arguments[0], &statement.location) {
                    Ok(value) => value,
                    Err(value) => {
                        result.diagnostics.push(value);
                        continue;
                    }
                };
                let last = match parse_offset(&statement.arguments[1], &statement.location) {
                    Ok(value) => value,
                    Err(value) => {
                        result.diagnostics.push(value);
                        continue;
                    }
                };
                let Some(indices) = macro_indices(first, last) else {
                    result.diagnostics.push(diagnostic(
                        "MACRO_APPEND range exceeds the supported size",
                        statement.location,
                    ));
                    continue;
                };
                let name_format = statement
                    .arguments
                    .get(2)
                    .map(String::as_str)
                    .unwrap_or("%s%d");
                let Some(format) = parse_macro_format(name_format) else {
                    result.diagnostics.push(diagnostic(
                        "MACRO_APPEND name format must contain one %s and one %d specifier",
                        statement.location,
                    ));
                    continue;
                };
                let Some(packet) = result.packets.last_mut() else {
                    result.diagnostics.push(diagnostic(
                        "MACRO_APPEND_START has no current packet",
                        statement.location,
                    ));
                    continue;
                };
                packet.source_statements.push(statement.clone());
                macro_append = Some(MacroAppend {
                    indices,
                    format,
                    item_start: packet.items.len(),
                    location: statement.location,
                });
                continue;
            }
            "MACRO_APPEND_END" => {
                if !statement.arguments.is_empty() {
                    result.diagnostics.push(diagnostic(
                        "MACRO_APPEND_END does not accept parameters",
                        statement.location,
                    ));
                    continue;
                }
                let Some(active_macro) = macro_append.take() else {
                    result.diagnostics.push(diagnostic(
                        "MACRO_APPEND_END has no preceding MACRO_APPEND_START",
                        statement.location,
                    ));
                    continue;
                };
                if let Some(packet) = result.packets.last_mut() {
                    packet.source_statements.push(statement);
                    expand_macro_append(packet, active_macro, &mut result.diagnostics);
                } else {
                    result.diagnostics.push(diagnostic(
                        "MACRO_APPEND_END has no current packet",
                        active_macro.location,
                    ));
                }
                continue;
            }
            "SELECT_TELEMETRY" | "SELECT_COMMAND" => {
                if statement.arguments.len() != 2 {
                    result.diagnostics.push(diagnostic(
                        format!("{} requires target and packet names", statement.keyword),
                        statement.location,
                    ));
                    selected_packet = None;
                    selected_item = None;
                    continue;
                }
                let target = statement.arguments[0].clone();
                let packet = statement.arguments[1].clone();
                result.overrides.push(PacketOverride {
                    target: target.clone(),
                    packet: packet.clone(),
                    item: None,
                    statement: statement.clone(),
                    generic_block: None,
                });
                selected_packet = Some((target, packet));
                selected_item = None;
                continue;
            }
            "SELECT_ITEM" | "SELECT_PARAMETER" => {
                let context = selected_packet.clone().or_else(|| {
                    result
                        .packets
                        .last()
                        .map(|packet| (packet.target.clone(), packet.name.clone()))
                });
                let Some((target, packet)) = context else {
                    result.diagnostics.push(diagnostic(
                        format!("{} has no selected packet", statement.keyword),
                        statement.location,
                    ));
                    continue;
                };
                let Some(item) = statement.arguments.first() else {
                    result.diagnostics.push(diagnostic(
                        format!("{} requires an item name", statement.keyword),
                        statement.location,
                    ));
                    continue;
                };
                selected_item = Some(item.clone());
                result.overrides.push(PacketOverride {
                    target: target.clone(),
                    packet: packet.clone(),
                    item: selected_item.clone(),
                    statement,
                    generic_block: None,
                });
                selected_packet = Some((target, packet));
                continue;
            }
            "DELETE_ITEM" | "DELETE_PARAMETER" => {
                let context = selected_packet.clone().or_else(|| {
                    result
                        .packets
                        .last()
                        .map(|packet| (packet.target.clone(), packet.name.clone()))
                });
                let Some((target, packet)) = context else {
                    result.diagnostics.push(diagnostic(
                        format!("{} has no selected packet", statement.keyword),
                        statement.location,
                    ));
                    continue;
                };
                let Some(item) = statement.arguments.first() else {
                    result.diagnostics.push(diagnostic(
                        format!("{} requires an item name", statement.keyword),
                        statement.location,
                    ));
                    continue;
                };
                result.overrides.push(PacketOverride {
                    target,
                    packet,
                    item: Some(item.clone()),
                    statement,
                    generic_block: None,
                });
                continue;
            }
            _ => {}
        }

        if let Some((target, packet)) = selected_packet.as_ref() {
            if is_modifier(&statement.keyword) || is_packet_modifier(&statement.keyword) {
                result.overrides.push(PacketOverride {
                    target: target.clone(),
                    packet: packet.clone(),
                    item: selected_item.clone(),
                    statement,
                    generic_block: None,
                });
                continue;
            }
        }

        if !matches!(statement.keyword.as_str(), "COMMAND" | "TELEMETRY") {
            if let Some(packet) = result.packets.last_mut() {
                packet.source_statements.push(statement.clone());
                if is_modifier(&statement.keyword) {
                    if let Some(item) = packet.items.last_mut() {
                        item.source_statements.push(statement.clone());
                    }
                }
            }
        }

        match statement.keyword.as_str() {
            "COMMAND" | "TELEMETRY" => {
                if let Some(active_macro) = macro_append.take() {
                    result.diagnostics.push(diagnostic(
                        "packet ended before MACRO_APPEND_END",
                        active_macro.location,
                    ));
                }
                selected_packet = None;
                selected_item = None;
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
                    description: description.cloned(),
                    items: Vec::new(),
                    length_bits: 0,
                    location: statement.location.clone(),
                    origin: ModelOrigin::Source,
                    source_statements: vec![statement],
                    processors: Vec::new(),
                    allow_short: false,
                    disabled: false,
                    disable_messages: false,
                    hidden: false,
                    hazardous_description: None,
                    metadata: HashMap::new(),
                });
            }
            "PROCESSOR" => {
                let Some(packet) = result.packets.last_mut() else {
                    result
                        .diagnostics
                        .push(diagnostic("PROCESSOR has no packet", statement.location));
                    continue;
                };
                if statement.arguments.len() < 2 {
                    result.diagnostics.push(diagnostic(
                        "PROCESSOR requires a name and class",
                        statement.location,
                    ));
                    continue;
                }
                set_processor(packet, &statement);
            }
            "ALLOW_SHORT" | "HAZARDOUS" | "DISABLED" | "DISABLE_MESSAGES" | "HIDDEN" | "META" => {}
            "LIMITS_RESPONSE"
                if result
                    .packets
                    .last()
                    .and_then(|packet| packet.items.last())
                    .is_none() =>
            {
                result.diagnostics.push(diagnostic(
                    "LIMITS_RESPONSE has no current item",
                    statement.location,
                ));
            }
            keyword
                if is_modifier(keyword)
                    && !matches!(
                        keyword,
                        "META"
                            | "DESCRIPTION"
                            | "GENERIC_READ_CONVERSION_START"
                            | "GENERIC_READ_CONVERSION_END"
                            | "GENERIC_WRITE_CONVERSION_START"
                            | "GENERIC_WRITE_CONVERSION_END"
                    )
                    && result
                        .packets
                        .last()
                        .and_then(|packet| packet.items.last())
                        .is_none() =>
            {
                result.diagnostics.push(diagnostic(
                    format!("{keyword} has no current item"),
                    statement.location,
                ));
            }
            "ITEM" | "PARAMETER" | "ID_ITEM" | "ID_PARAMETER" | "ARRAY_ITEM"
            | "ARRAY_PARAMETER" => {
                let Some(packet) = result.packets.last_mut() else {
                    result.diagnostics.push(diagnostic(
                        "item declaration has no packet",
                        statement.location.clone(),
                    ));
                    continue;
                };
                let kind = match statement.keyword.as_str() {
                    "ITEM" | "ID_ITEM" => ItemKind::Item,
                    "ARRAY_ITEM" => ItemKind::ArrayItem,
                    "ARRAY_PARAMETER" => ItemKind::ArrayParameter,
                    _ => ItemKind::Parameter,
                };
                let data_type_index = match statement.keyword.as_str() {
                    "ITEM" | "PARAMETER" | "ID_ITEM" | "ID_PARAMETER" | "ARRAY_ITEM"
                    | "ARRAY_PARAMETER" => 3,
                    _ => unreachable!(),
                };
                match parse_fixed_item(&statement, kind, data_type_index) {
                    Ok(item) => {
                        packet.items.push(item);
                        if update_packet_length(packet).is_none() {
                            result.diagnostics.push(diagnostic(
                                "packet length exceeds the supported range",
                                statement.location.clone(),
                            ));
                        }
                    }
                    Err(value) => result.diagnostics.push(value),
                }
            }
            "APPEND_ITEM"
            | "APPEND_PARAMETER"
            | "APPEND_ID_ITEM"
            | "APPEND_ID_PARAMETER"
            | "APPEND_ARRAY_PARAMETER" => {
                let Some(packet) = result.packets.last_mut() else {
                    result.diagnostics.push(diagnostic(
                        "item declaration has no packet",
                        statement.location.clone(),
                    ));
                    continue;
                };
                let kind = match statement.keyword.as_str() {
                    "APPEND_ITEM" | "APPEND_ID_ITEM" => ItemKind::Item,
                    "APPEND_ARRAY_PARAMETER" => ItemKind::ArrayParameter,
                    _ => ItemKind::Parameter,
                };
                match parse_append_item(&statement, kind, 2, packet.length_bits) {
                    Ok(item) => {
                        packet.items.push(item);
                        if update_packet_length(packet).is_none() {
                            result.diagnostics.push(diagnostic(
                                "packet length exceeds the supported range",
                                statement.location.clone(),
                            ));
                        }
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
                        packet.items.push(item);
                        if update_packet_length(packet).is_none() {
                            result.diagnostics.push(diagnostic(
                                "packet length exceeds the supported range",
                                statement.location.clone(),
                            ));
                        }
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

    if let Some(active_macro) = macro_append {
        result.diagnostics.push(diagnostic(
            "file ended before MACRO_APPEND_END",
            active_macro.location,
        ));
    }

    for packet in &mut result.packets {
        let mut item_declarations_started = false;
        for statement in &packet.source_statements {
            if matches!(
                statement.keyword.as_str(),
                "ITEM"
                    | "PARAMETER"
                    | "ID_ITEM"
                    | "ID_PARAMETER"
                    | "ARRAY_ITEM"
                    | "ARRAY_PARAMETER"
                    | "APPEND_ITEM"
                    | "APPEND_PARAMETER"
                    | "APPEND_ARRAY_ITEM"
                    | "APPEND_ARRAY_PARAMETER"
                    | "APPEND_ID_ITEM"
                    | "APPEND_ID_PARAMETER"
            ) {
                item_declarations_started = true;
            }
            match statement.keyword.as_str() {
                "ALLOW_SHORT" if statement.arguments.len() <= 1 => packet.allow_short = true,
                "ALLOW_SHORT" => result.diagnostics.push(diagnostic(
                    "ALLOW_SHORT accepts at most one argument",
                    statement.location.clone(),
                )),
                "HAZARDOUS" if statement.arguments.len() <= 1 => {
                    packet.hazardous_description = statement.arguments.first().cloned();
                }
                "HAZARDOUS" => result.diagnostics.push(diagnostic(
                    "HAZARDOUS accepts at most one argument",
                    statement.location.clone(),
                )),
                "DISABLED" | "HIDDEN" if statement.arguments.is_empty() => {
                    packet.hidden = true;
                    if statement.keyword == "DISABLED" {
                        packet.disabled = true;
                    }
                }
                "DISABLE_MESSAGES" if statement.arguments.is_empty() => {
                    packet.disable_messages = true
                }
                "DISABLED" | "HIDDEN" | "DISABLE_MESSAGES" => result.diagnostics.push(diagnostic(
                    format!("{} does not accept parameters", statement.keyword),
                    statement.location.clone(),
                )),
                "META" if !item_declarations_started && !statement.arguments.is_empty() => {
                    packet.metadata.insert(
                        statement.arguments[0].to_uppercase(),
                        statement.arguments.iter().skip(1).cloned().collect(),
                    );
                }
                "META" if !item_declarations_started => result.diagnostics.push(diagnostic(
                    "META requires a name",
                    statement.location.clone(),
                )),
                _ => {}
            }
        }
        for item in &mut packet.items {
            if matches!(item.kind, ItemKind::Item | ItemKind::ArrayItem)
                && packet.kind != PacketKind::Telemetry
            {
                result.diagnostics.push(diagnostic(
                    "ITEM types are only valid in telemetry packets",
                    item.location.clone(),
                ));
            }
            if matches!(item.kind, ItemKind::Parameter | ItemKind::ArrayParameter)
                && packet.kind != PacketKind::Command
            {
                result.diagnostics.push(diagnostic(
                    "PARAMETER types are only valid in command packets",
                    item.location.clone(),
                ));
            }
            if matches!(item.kind, ItemKind::ArrayItem | ItemKind::ArrayParameter)
                && item.data_type == DataType::Derived
            {
                result.diagnostics.push(diagnostic(
                    "DERIVED data type is not valid for arrays",
                    item.location.clone(),
                ));
            }
            parse_item_metadata(item, packet.kind, &mut result.diagnostics);
            if let Err((message, location)) = validate_constraints(item) {
                result.diagnostics.push(diagnostic(message, location));
            }
        }
    }

    for packet in &mut result.packets {
        let mut item_names = HashSet::new();
        packet.items.reverse();
        packet
            .items
            .retain(|item| item_names.insert(item.name.to_uppercase()));
        packet.items.reverse();
    }

    result
}

fn apply_packet_overrides(
    packets: &mut [PacketDefinition],
    overrides: Vec<PacketOverride>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let mut constraint_overrides = HashSet::new();
    for override_entry in overrides {
        let Some(packet) = packets.iter_mut().find(|packet| {
            packet.target == override_entry.target && packet.name == override_entry.packet
        }) else {
            diagnostics.push(diagnostic(
                format!(
                    "override references unknown packet '{} {}'",
                    override_entry.target, override_entry.packet
                ),
                override_entry.statement.location,
            ));
            continue;
        };

        match override_entry.statement.keyword.as_str() {
            "SELECT_TELEMETRY" | "SELECT_COMMAND" => {
                packet
                    .source_statements
                    .push(override_entry.statement.clone());
            }
            "SELECT_ITEM" | "SELECT_PARAMETER" => {
                let Some(item_name) = override_entry.item.as_deref() else {
                    continue;
                };
                let Some(item) = packet.items.iter_mut().find(|item| item.name == item_name) else {
                    diagnostics.push(diagnostic(
                        format!(
                            "override references unknown item '{}' in packet '{}'",
                            item_name, packet.name
                        ),
                        override_entry.statement.location,
                    ));
                    continue;
                };
                item.source_statements
                    .push(override_entry.statement.clone());
            }
            "DELETE_ITEM" | "DELETE_PARAMETER" => {
                let Some(item_name) = override_entry.item.as_deref() else {
                    continue;
                };
                let before = packet.items.len();
                packet.items.retain(|item| item.name != item_name);
                if packet.items.len() == before {
                    diagnostics.push(diagnostic(
                        format!(
                            "cannot delete unknown item '{}' from packet '{}'",
                            item_name, packet.name
                        ),
                        override_entry.statement.location,
                    ));
                }
            }
            "ALLOW_SHORT" if override_entry.statement.arguments.len() <= 1 => {
                packet.allow_short = true;
                packet.source_statements.push(override_entry.statement);
            }
            "HAZARDOUS" if override_entry.statement.arguments.len() <= 1 => {
                packet.hazardous_description = override_entry.statement.arguments.first().cloned();
                packet.source_statements.push(override_entry.statement);
            }
            "DISABLE_MESSAGES" if override_entry.statement.arguments.is_empty() => {
                packet.disable_messages = true;
                packet.source_statements.push(override_entry.statement);
            }
            "DISABLED" | "HIDDEN" if override_entry.statement.arguments.is_empty() => {
                packet.hidden = true;
                if override_entry.statement.keyword == "DISABLED" {
                    packet.disabled = true;
                }
                packet.source_statements.push(override_entry.statement);
            }
            "PROCESSOR" if override_entry.statement.arguments.len() >= 2 => {
                set_processor(packet, &override_entry.statement);
                packet.source_statements.push(override_entry.statement);
            }
            "META" if override_entry.item.is_none() => {
                if let Some(name) = override_entry.statement.arguments.first() {
                    packet.metadata.insert(
                        name.to_uppercase(),
                        override_entry
                            .statement
                            .arguments
                            .iter()
                            .skip(1)
                            .cloned()
                            .collect(),
                    );
                    packet.source_statements.push(override_entry.statement);
                } else {
                    diagnostics.push(diagnostic(
                        "META requires a name",
                        override_entry.statement.location,
                    ));
                }
            }
            "ALLOW_SHORT" | "HAZARDOUS" | "DISABLE_MESSAGES" | "DISABLED" | "HIDDEN"
            | "PROCESSOR" => diagnostics.push(diagnostic(
                format!(
                    "invalid parameters for '{}'",
                    override_entry.statement.keyword
                ),
                override_entry.statement.location,
            )),
            _ => {
                if let Some(item_name) = override_entry.item.as_deref() {
                    if let Some(item) = packet.items.iter_mut().find(|item| item.name == item_name)
                    {
                        if matches!(
                            override_entry.statement.keyword.as_str(),
                            "MINIMUM_VALUE" | "MAXIMUM_VALUE" | "DEFAULT_VALUE"
                        ) {
                            constraint_overrides.insert((
                                packet.target.clone(),
                                packet.name.clone(),
                                item.name.clone(),
                            ));
                        }
                        item.source_statements
                            .push(override_entry.statement.clone());
                        if let Some(block) = override_entry.generic_block {
                            item.generic_conversions.push(block);
                        }
                    } else {
                        diagnostics.push(diagnostic(
                            format!(
                                "modifier references unknown item '{}' in packet '{}'",
                                item_name, packet.name
                            ),
                            override_entry.statement.location,
                        ));
                    }
                } else if override_entry.statement.keyword == "LIMITS_RESPONSE" {
                    diagnostics.push(diagnostic(
                        "LIMITS_RESPONSE has no current item",
                        override_entry.statement.location,
                    ));
                } else {
                    packet.source_statements.push(override_entry.statement);
                }
            }
        }
    }
    for packet in packets {
        for item in &mut packet.items {
            if item.origin != ModelOrigin::ReservedTelemetryItem {
                item.states.clear();
                item.limits.clear();
                item.limits_response = None;
                item.conversions.clear();
                item.units = None;
                item.format_string = None;
            }
            parse_item_metadata(item, packet.kind, diagnostics);
            if constraint_overrides.contains(&(
                packet.target.clone(),
                packet.name.clone(),
                item.name.clone(),
            )) {
                if let Err((message, location)) = validate_constraints(item) {
                    diagnostics.push(diagnostic(message, location));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::fs;

    #[test]
    fn limits_groups_match_ruby_for_case_and_repeated_declarations() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let path = root.join("phase0/limits-groups.txt");
        let source = fs::read_to_string(&path).unwrap();
        let mut diagnostics = Vec::new();
        let groups = parse_limits_groups(&path, &source, &mut diagnostics);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let mut actual = BTreeMap::new();
        for group in &groups {
            let items: Vec<_> = group
                .items
                .iter()
                .map(|item| [&item.target, &item.packet, &item.item])
                .collect();
            assert!(actual.insert(&group.name, items).is_none());
        }
        let golden: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(root.join("corpus/golden/packet_model_demo.jsonl")).unwrap(),
        )
        .unwrap();
        assert_eq!(serde_json::json!(actual), golden["limits_group_cases"]);
        let merged = groups
            .iter()
            .find(|group| group.name == "MIXED_CASE")
            .unwrap();
        assert_eq!(merged.location.line, 1);
        assert_eq!(
            merged
                .items
                .iter()
                .map(|item| item.location.line)
                .collect::<Vec<_>>(),
            [2, 6, 7]
        );
        assert_eq!(merged.location.path, path);
    }

    #[test]
    fn limits_groups_across_packet_files_match_ruby() {
        let reference: serde_json::Value = serde_json::from_str(include_str!(
            "../../../corpus/golden/limits_group_files.json"
        ))
        .unwrap();
        let mut statements = Vec::new();
        for source in reference["sources"].as_array().unwrap() {
            let parsed = parse_packet_file("group-file.txt", source.as_str().unwrap());
            assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
            statements.extend(parsed.limits_group_statements);
        }
        let mut diagnostics = Vec::new();
        let groups = collect_limits_groups(statements, &mut diagnostics);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let actual: BTreeMap<_, _> = groups
            .iter()
            .map(|group| {
                (
                    &group.name,
                    group
                        .items
                        .iter()
                        .map(|item| [&item.target, &item.packet, &item.item])
                        .collect::<Vec<_>>(),
                )
            })
            .collect();
        assert_eq!(serde_json::json!(actual), reference["groups"]);
    }

    #[test]
    fn limits_groups_report_malformed_declarations_at_source() {
        let mut diagnostics = Vec::new();
        let groups = parse_limits_groups(
            Path::new("groups.txt"),
            "LIMITS_GROUP_ITEM INST STATUS VALUE\n\
             LIMITS_GROUP\n\
             LIMITS_GROUP GOOD\n\
             LIMITS_GROUP_ITEM INST STATUS\n",
            &mut diagnostics,
        );
        assert_eq!(groups.len(), 1);
        assert_eq!(diagnostics.len(), 3, "{diagnostics:?}");

        assert_eq!(
            diagnostics
                .iter()
                .map(|diagnostic| diagnostic.location.line)
                .collect::<Vec<_>>(),
            [1, 2, 4]
        );
    }

    #[test]
    fn orphan_limits_group_item_is_an_intentional_rust_diagnostic() {
        let mut diagnostics = Vec::new();
        let groups = parse_limits_groups(
            Path::new("groups.txt"),
            "LIMITS_GROUP_ITEM INST STATUS VALUE\nLIMITS_GROUP VALID\n",
            &mut diagnostics,
        );
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].name, "VALID");
        assert_eq!(diagnostics.len(), 1);
        assert!(diagnostics[0].message.contains("no preceding LIMITS_GROUP"));
        assert_eq!(diagnostics[0].location.line, 1);
        assert_eq!(diagnostics[0].location.column, 1);
    }

    #[test]
    fn packet_discovery_does_not_recurse_through_directory_symlinks() {
        use std::io::ErrorKind;

        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "starweaves-symlink-discovery-{}-{nonce}",
            std::process::id()
        ));
        let source = root.join("source");
        fs::create_dir_all(&source).unwrap();
        fs::write(
            source.join("packet.txt"),
            "TELEMETRY INST TEST BIG_ENDIAN\n",
        )
        .unwrap();
        let link = root.join("linked");
        #[cfg(unix)]
        let linked = std::os::unix::fs::symlink(&source, &link);
        #[cfg(windows)]
        let linked = std::os::windows::fs::symlink_dir(&source, &link);
        if let Err(error) = linked {
            if error.kind() == ErrorKind::PermissionDenied
                || cfg!(windows) && error.raw_os_error() == Some(1314)
            {
                fs::remove_dir_all(&root).unwrap();
                return;
            }
            panic!("create directory symlink: {error}");
        }

        let mut files = Vec::new();
        let mut diagnostics = Vec::new();
        discover_packet_files(&root, &mut files, &mut diagnostics, false);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        assert_eq!(files, [source.join("packet.txt")]);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn limits_group_diagnostics_identify_the_offending_declarations() {
        let mut diagnostics = Vec::new();
        let groups = parse_limits_groups(
            Path::new("groups.txt"),
            " \u{2003}LIMITS_GROUP_ITEM INST STATUS VALUE\n\
             \u{2003}LIMITS_GROUP\n\
             LIMITS_GROUP GOOD\n\
             \u{2003}\u{2003}LIMITS_GROUP_ITEM INST STATUS MISSING\n\
             \u{2003}UNKNOWN value\n",
            &mut diagnostics,
        );
        validate_limits_groups(&groups, &[], &mut diagnostics);
        for (message, line, column) in [
            ("no preceding LIMITS_GROUP", 1, 3),
            ("invalid parameters", 2, 2),
            ("unknown telemetry item", 4, 3),
            ("unknown limits group keyword", 5, 2),
        ] {
            let diagnostic = diagnostics
                .iter()
                .find(|diagnostic| diagnostic.message.contains(message))
                .unwrap_or_else(|| panic!("{message}: {diagnostics:?}"));
            assert_eq!(diagnostic.location.path, Path::new("groups.txt"));
            assert_eq!(
                (diagnostic.location.line, diagnostic.location.column),
                (line, column)
            );
        }
    }

    #[test]
    fn limits_group_references_must_be_telemetry_items() {
        let packets = parse_packet_file(
            "packets.txt",
            "COMMAND INST COMMAND_ONLY BIG_ENDIAN\n\
             APPEND_PARAMETER VALUE 8 UINT 0 10 5\n\
             TELEMETRY INST STATUS BIG_ENDIAN\n\
             APPEND_ITEM VALUE 8 UINT\n",
        );
        assert!(packets.diagnostics.is_empty(), "{:?}", packets.diagnostics);
        let mut diagnostics = Vec::new();
        let groups = parse_limits_groups(
            Path::new("groups.txt"),
            "LIMITS_GROUP EXAMPLE\n\
             LIMITS_GROUP_ITEM INST COMMAND_ONLY VALUE\n\
             LIMITS_GROUP_ITEM INST STATUS VALUE\n\
             LIMITS_GROUP_ITEM INST STATUS MISSING\n",
            &mut diagnostics,
        );
        validate_limits_groups(&groups, &packets.packets, &mut diagnostics);
        assert_eq!(diagnostics.len(), 2, "{diagnostics:?}");
        assert!(diagnostics
            .iter()
            .all(|d| d.message.contains("unknown telemetry item")));
        assert_eq!(
            diagnostics
                .iter()
                .map(|d| d.location.line)
                .collect::<Vec<_>>(),
            [2, 4]
        );
    }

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
    fn models_processors_segmented_conversions_and_item_metadata() {
        let result = parse_packet_file(
            "telemetry.txt",
            "COMMAND INST STATUS BIG_ENDIAN \"Status\"\n\
             ALLOW_SHORT\n\
             HAZARDOUS \"May damage hardware\"\n\
             DISABLE_MESSAGES\n\
             DISABLED\n\
             META TYPE \"status\"\n\
             PROCESSOR TEMP1 statistics_processor.rb TEMP1 100\n\
             APPEND_PARAMETER VALUE 16 UINT 0 100 5 \"Value\"\n\
             MINIMUM_VALUE 0\n\
             MAXIMUM_VALUE 100\n\
             DEFAULT_VALUE 5\n\
             DESCRIPTION \"Updated value\"\n\
             REQUIRED\n\
             OVERFLOW ERROR_ALLOW_HEX\n\
             META SOURCE \"sensor\"\n\
             SEG_POLY_READ_CONVERSION 0 10 1.0 0.0\n\
             GENERIC_READ_CONVERSION_START UINT 8\n\
               value = packet.read('VALUE')\n\
             GENERIC_READ_CONVERSION_END\n",
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        let packet = &result.packets[0];
        assert!(packet.allow_short);
        assert!(packet.disabled);
        assert!(packet.hidden);
        assert!(packet.disable_messages);
        assert_eq!(
            packet.hazardous_description.as_deref(),
            Some("May damage hardware")
        );
        assert_eq!(
            packet.metadata.get("TYPE").map(Vec::as_slice),
            Some(&["status".to_string()][..])
        );
        assert_eq!(packet.processors.len(), 1);
        assert_eq!(packet.processors[0].name, "TEMP1");
        assert_eq!(packet.processors[0].class_name, "statistics_processor.rb");
        let item = &packet.items[0];
        assert_eq!(item.constraints.minimum.as_deref(), Some("0"));
        assert_eq!(item.constraints.maximum.as_deref(), Some("100"));
        assert_eq!(item.constraints.default_value.as_deref(), Some("5"));
        assert_eq!(item.description.as_deref(), Some("Updated value"));
        assert!(item.required);
        assert_eq!(item.overflow.as_deref(), Some("ERROR_ALLOW_HEX"));
        assert_eq!(
            item.metadata.get("SOURCE").map(Vec::as_slice),
            Some(&["sensor".to_string()][..])
        );
        assert!(matches!(
            item.conversions[0],
            ConversionDefinition::SegmentedRead { .. }
        ));
        assert_eq!(item.generic_conversions.len(), 1);
        assert_eq!(item.generic_conversions[0].arguments, ["UINT", "8"]);
        assert!(item.generic_conversions[0].body.contains("packet.read"));
        assert_eq!(item.generic_conversions[0].location.line, 17);
    }

    #[test]
    fn retains_identifier_values_for_fixed_and_appended_items() {
        let result = parse_packet_file(
            "identifiers.txt",
            "TELEMETRY INST ID_TLM BIG_ENDIAN \"Telemetry IDs\"\n\
             ID_ITEM FIXED 0 8 UINT 7 \"Fixed ID\"\n\
             APPEND_ID_ITEM APPENDED 8 UINT 9 \"Appended ID\"\n\
             COMMAND INST ID_CMD BIG_ENDIAN \"Command IDs\"\n\
             ID_PARAMETER FIXED 0 8 UINT 0 10 5 \"Fixed ID parameter\"\n\
             APPEND_ID_PARAMETER APPENDED 8 UINT 0 10 6 \"Appended ID parameter\"\n",
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        assert_eq!(result.packets[0].items[0].id_value.as_deref(), Some("7"));
        assert_eq!(result.packets[0].items[1].id_value.as_deref(), Some("9"));
        assert_eq!(result.packets[1].items[0].id_value.as_deref(), Some("5"));
        assert_eq!(result.packets[1].items[1].id_value.as_deref(), Some("6"));
    }

    #[test]
    fn computes_array_element_counts_from_total_bit_sizes() {
        let result = parse_packet_file(
            "arrays.txt",
            "TELEMETRY INST ARRAYS BIG_ENDIAN \"Arrays\"\n\
             ARRAY_ITEM FIXED 0 8 UINT 32 \"Fixed array\"\n\
             APPEND_ARRAY_ITEM APPENDED 16 UINT 32 \"Appended array\"\n\
             COMMAND INST SET_ARRAY BIG_ENDIAN \"Set array\"\n\
             APPEND_ARRAY_PARAMETER VALUES 8 UINT 32 \"Parameter array\"\n\
             ARRAY_PARAMETER DYNAMIC 64 32 UINT -8 \"Dynamic array\"\n",
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        assert_eq!(result.packets[0].items[0].array_length, Some(4));
        assert_eq!(result.packets[0].items[1].array_length, Some(2));
        assert_eq!(result.packets[0].length_bits, 64);
        assert_eq!(result.packets[1].items[0].array_length, Some(4));
        assert_eq!(result.packets[1].items[1].array_size_bits, Some(-8));
        assert_eq!(result.packets[1].items[1].array_length, None);
    }

    #[test]
    fn computes_dynamic_array_and_trailing_item_minimum_length() {
        let result = parse_packet_file(
            "dynamic.txt",
            "COMMAND INST DYNAMIC BIG_ENDIAN\n\
             PARAMETER HEADER 0 64 UINT MIN MAX 0\n\
             ARRAY_PARAMETER DATA 64 32 UINT -8\n\
             PARAMETER CRC -8 8 UINT MIN MAX 0\n",
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        let packet = &result.packets[0];
        assert_eq!(packet.length_bits, 72);
        assert_eq!(packet.items[1].array_size_bits, Some(-8));
        assert_eq!(packet.items[1].array_length, None);
        assert!(packet.items.iter().all(|item| item.description.is_none()));
    }

    #[test]
    fn preserves_quoted_and_binary_string_defaults() {
        let result = parse_packet_file(
            "defaults.txt",
            "COMMAND INST DEFAULTS BIG_ENDIAN\n\
             APPEND_PARAMETER BINARY 32 STRING 0xDEADBEEF\n\
             APPEND_PARAMETER TEXT 80 STRING \"0xDEADBEEF\"\n\
             APPEND_PARAMETER OVERRIDE 80 STRING \"initial\"\n\
             DEFAULT_VALUE 0xDEADBEEF\n",
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        let items = &result.packets[0].items;
        assert_eq!(
            items[0].constraints.default_value.as_deref(),
            Some("0xDEADBEEF")
        );
        assert!(!items[0].constraints.default_value_quoted);
        assert_eq!(
            items[1].constraints.default_value.as_deref(),
            Some("0xDEADBEEF")
        );
        assert!(items[1].constraints.default_value_quoted);
        assert_eq!(
            items[2].constraints.default_value.as_deref(),
            Some("0xDEADBEEF")
        );
        assert!(!items[2].constraints.default_value_quoted);
    }

    #[test]
    fn reports_conflicting_system_meta_command() {
        let mut result = parse_packet_file(
            "meta.txt",
            "TELEMETRY SYSTEM META BIG_ENDIAN\n\
             APPEND_ITEM PKTID 8 UINT\n\
             COMMAND SYSTEM META BIG_ENDIAN\n\
             APPEND_PARAMETER PKTID 8 UINT 0 255 1\n",
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        setup_system_meta(
            &mut result.packets,
            &mut result.diagnostics,
            &SourceLocation {
                path: PathBuf::from("system.txt"),
                line: 1,
                column: 1,
            },
        );
        assert_eq!(result.packets.len(), 2);
        assert_eq!(result.diagnostics.len(), 1);
        assert!(result.diagnostics[0].message.contains("reserved"));
        assert_eq!(result.diagnostics[0].location.line, 3);
    }

    #[test]
    fn system_meta_fallbacks_match_ruby_cases() {
        use serde_json::{json, Value};

        fn snapshot(packet: &PacketDefinition) -> Value {
            json!({
                "description": packet.description,
                "byte_order": match packet.byte_order {
                    ByteOrder::BigEndian => "BIG_ENDIAN",
                    ByteOrder::LittleEndian => "LITTLE_ENDIAN",
                },
                "disabled": packet.disabled,
                "allow_short": packet.allow_short,
                "hazardous": packet.hazardous_description.is_some(),
                "hazardous_description": packet.hazardous_description,
                "disable_messages": packet.disable_messages,
                "hidden": packet.hidden,
                "metadata": packet.metadata,
                "length_bits": packet.length_bits,
                "items": packet.items.iter().map(|item| json!({
                    "name": item.name,
                    "bit_offset": item.bit_offset,
                    "bit_size": item.bit_size,
                    "data_type": match item.data_type {
                        DataType::Uint => "UINT",
                        DataType::Int => "INT",
                        DataType::Float => "FLOAT",
                        DataType::String => "STRING",
                        DataType::Block => "BLOCK",
                        DataType::Derived => "DERIVED",
                    },
                    "id_value": item.id_value.as_ref().map(|value| value.parse::<i64>().unwrap()),
                    "description": item.description,
                    "metadata": item.metadata,
                })).collect::<Vec<_>>(),
            })
        }

        let cases: Vec<Value> = serde_json::from_str(include_str!(
            "../../../corpus/golden/system_meta_cases.json"
        ))
        .expect("Ruby SYSTEM META cases");
        assert_eq!(cases.len(), 10);
        for case in cases {
            let name = case["name"].as_str().unwrap();
            let source = case["source"].as_str().unwrap();
            let mut parsed = parse_packet_file("meta.txt", source);
            assert!(
                parsed.diagnostics.is_empty(),
                "{name}: {:?}",
                parsed.diagnostics
            );
            for packet in &mut parsed.packets {
                if packet.kind == PacketKind::Telemetry {
                    add_reserved_telemetry_items(packet);
                }
            }
            apply_packet_overrides(
                &mut parsed.packets,
                parsed.overrides,
                &mut parsed.diagnostics,
            );
            assert!(
                parsed.diagnostics.is_empty(),
                "{name}: {:?}",
                parsed.diagnostics
            );
            setup_system_meta(
                &mut parsed.packets,
                &mut parsed.diagnostics,
                &SourceLocation {
                    path: PathBuf::from("system.txt"),
                    line: 1,
                    column: 1,
                },
            );
            let fallback_location = match name {
                "missing" => Some(("system.txt", 1)),
                "missing_item" | "override_delete" => Some(("meta.txt", 1)),
                "wrong_size" => Some(("meta.txt", 2)),
                "wrong_offset" | "conflicting_command" => {
                    Some(("meta.txt", if name == "wrong_offset" { 3 } else { 7 }))
                }
                "valid_extended"
                | "explicit_reserved"
                | "override_description"
                | "override_packet_and_item" => None,
                _ => panic!("unexpected case: {name}"),
            };
            if let Some((path, line)) = fallback_location {
                assert_eq!(
                    parsed.diagnostics.len(),
                    1,
                    "{name}: {:?}",
                    parsed.diagnostics
                );
                assert_eq!(parsed.diagnostics[0].location.path, Path::new(path));
                assert_eq!(parsed.diagnostics[0].location.line, line);
            } else {
                assert!(
                    parsed.diagnostics.is_empty(),
                    "{name}: {:?}",
                    parsed.diagnostics
                );
            }

            for (kind, key) in [
                (PacketKind::Telemetry, "telemetry"),
                (PacketKind::Command, "command"),
            ] {
                let packet = parsed
                    .packets
                    .iter()
                    .find(|packet| {
                        packet.kind == kind && packet.target == "SYSTEM" && packet.name == "META"
                    })
                    .unwrap_or_else(|| panic!("{name}: missing {key}"));
                assert_eq!(snapshot(packet), case[key], "{name}: {key}");
                if kind == PacketKind::Telemetry && fallback_location.is_some() {
                    assert_eq!(packet.origin, ModelOrigin::SystemMetaTelemetry);
                    assert!(packet.source_statements.is_empty());
                    assert!(packet.items.iter().all(|item| {
                        item.location == packet.location
                            && matches!(
                                item.origin,
                                ModelOrigin::SystemMetaTelemetry
                                    | ModelOrigin::ReservedTelemetryItem
                            )
                    }));
                }
            }
        }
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
    fn reports_invalid_command_only_modifier_at_its_source_line() {
        let result = parse_packet_file(
            "telemetry.txt",
            "TELEMETRY INST STATUS BIG_ENDIAN \"Status\"\n\
             APPEND_ITEM VALUE 8 UINT \"Value\"\n\
             REQUIRED\n",
        );
        assert_eq!(result.diagnostics.len(), 1);
        assert_eq!(result.diagnostics[0].location.line, 3);
        assert!(result.diagnostics[0]
            .message
            .contains("REQUIRED only applies to command parameters"));
    }

    #[test]
    fn reports_incomplete_processor_declarations_at_their_source_line() {
        let result = parse_packet_file(
            "telemetry.txt",
            "TELEMETRY INST STATUS BIG_ENDIAN \"Status\"\n\
             PROCESSOR TEMP1\n",
        );
        assert_eq!(result.diagnostics.len(), 1);
        assert_eq!(result.diagnostics[0].location.line, 2);
        assert!(result.diagnostics[0]
            .message
            .contains("PROCESSOR requires a name and class"));
    }

    #[test]
    fn invalid_overrides_report_the_override_source() {
        let mut base = parse_packet_file(
            "base.txt",
            "TELEMETRY INST STATUS BIG_ENDIAN\nAPPEND_ITEM TEMP 8 UINT\n",
        );
        let overrides = parse_packet_file(
            "override.txt",
            "  SELECT_TELEMETRY INST MISSING\n\
             SELECT_TELEMETRY INST STATUS\n\
             \u{2003}SELECT_ITEM ABSENT\n\
             \u{2003}UNITS C C\n\
             \u{2003}DELETE_ITEM ABSENT\n\
             \u{2003}PROCESSOR NAME\n",
        );
        assert!(base.diagnostics.is_empty(), "{:?}", base.diagnostics);
        assert!(
            overrides.diagnostics.is_empty(),
            "{:?}",
            overrides.diagnostics
        );
        apply_packet_overrides(
            &mut base.packets,
            overrides.overrides,
            &mut base.diagnostics,
        );
        for (line, column, message) in [
            (1, 3, "override references unknown packet"),
            (3, 2, "override references unknown item"),
            (4, 2, "modifier references unknown item"),
            (5, 2, "cannot delete unknown item"),
            (6, 2, "invalid parameters for 'PROCESSOR'"),
        ] {
            let diagnostic = base
                .diagnostics
                .iter()
                .find(|diagnostic| diagnostic.message.contains(message))
                .unwrap_or_else(|| panic!("{message}: {:?}", base.diagnostics));
            assert_eq!(diagnostic.location.path, Path::new("override.txt"));
            assert_eq!(
                (diagnostic.location.line, diagnostic.location.column),
                (line, column)
            );
        }
    }

    #[test]
    fn constraint_and_units_locations_follow_overrides() {
        let mut base = parse_packet_file(
            "base.txt",
            "COMMAND INST SET BIG_ENDIAN \"Set\"\n\
             PARAMETER VALUE 0 8 UINT 0 10 5 \"Value\"\n\
             TELEMETRY INST STATUS BIG_ENDIAN \"Status\"\n\
             APPEND_ITEM TEMP 8 UINT \"Temperature\"\n\
             UNITS CELSIUS C\n",
        );
        let overrides = parse_packet_file(
            "overrides.txt",
            "SELECT_COMMAND INST SET\n\
             SELECT_PARAMETER VALUE\n\
             MINIMUM_VALUE 1\n\
             DEFAULT_VALUE 7\n\
             SELECT_TELEMETRY INST STATUS\n\
             SELECT_ITEM TEMP\n\
             UNITS KELVIN K\n",
        );
        assert!(base.diagnostics.is_empty(), "{:?}", base.diagnostics);
        assert!(
            overrides.diagnostics.is_empty(),
            "{:?}",
            overrides.diagnostics
        );
        apply_packet_overrides(
            &mut base.packets,
            overrides.overrides,
            &mut base.diagnostics,
        );
        assert!(base.diagnostics.is_empty(), "{:?}", base.diagnostics);
        let constraints = &base.packets[0].items[0].constraints;
        assert_eq!(constraints.minimum_location.as_ref().unwrap().line, 3);
        assert_eq!(
            constraints.minimum_location.as_ref().unwrap().path,
            Path::new("overrides.txt")
        );
        assert_eq!(constraints.maximum_location.as_ref().unwrap().line, 2);
        assert_eq!(
            constraints.maximum_location.as_ref().unwrap().path,
            Path::new("base.txt")
        );
        assert_eq!(constraints.default_value_location.as_ref().unwrap().line, 4);
        let units = base.packets[1].items[0].units.as_ref().unwrap();
        assert_eq!(units.location.path, Path::new("overrides.txt"));
        assert_eq!(units.location.line, 7);
    }

    #[test]
    fn limits_response_override_preserves_arguments_and_location() {
        let mut base = parse_packet_file(
            "telemetry.txt",
            "TELEMETRY INST STATUS BIG_ENDIAN \"Status\"\n\
             APPEND_ITEM TEMP 8 UINT \"Temperature\"\n\
             LIMITS_RESPONSE old_response.rb old\n",
        );
        let overrides = parse_packet_file(
            "override.txt",
            "SELECT_TELEMETRY INST STATUS\n\
             SELECT_ITEM TEMP\n\
             LIMITS_RESPONSE new_response.rb \"high alarm\" 7\n",
        );
        assert!(
            overrides.diagnostics.is_empty(),
            "{:?}",
            overrides.diagnostics
        );
        apply_packet_overrides(
            &mut base.packets,
            overrides.overrides,
            &mut base.diagnostics,
        );
        assert!(base.diagnostics.is_empty(), "{:?}", base.diagnostics);
        let response = base.packets[0].items[0].limits_response.as_ref().unwrap();
        assert_eq!(response.class_name, "new_response.rb");
        assert_eq!(response.arguments, ["high alarm", "7"]);
        assert_eq!(response.location.path, Path::new("override.txt"));
        assert_eq!(response.location.line, 3);
    }

    #[test]
    fn rejects_invalid_limits_response_context_and_missing_class() {
        let result = parse_packet_file(
            "invalid.txt",
            "LIMITS_RESPONSE example.rb\n\
             TELEMETRY INST STATUS BIG_ENDIAN \"Status\"\n\
             APPEND_ITEM TEMP 8 UINT \"Temperature\"\n\
             LIMITS_RESPONSE\n\
             COMMAND INST SET BIG_ENDIAN \"Set\"\n\
             PARAMETER VALUE 0 8 UINT 0 10 5 \"Value\"\n\
             LIMITS_RESPONSE example.rb\n",
        );
        assert_eq!(result.diagnostics.len(), 3, "{:?}", result.diagnostics);
        for (line, message) in [
            (1, "no current item"),
            (4, "requires a response class"),
            (7, "only applies to telemetry"),
        ] {
            assert!(
                result.diagnostics.iter().any(|diagnostic| {
                    diagnostic.location.line == line && diagnostic.message.contains(message)
                }),
                "missing diagnostic for line {line}: {:?}",
                result.diagnostics
            );
        }

        let mut base = parse_packet_file(
            "telemetry.txt",
            "TELEMETRY INST STATUS BIG_ENDIAN \"Status\"\n\
             APPEND_ITEM TEMP 8 UINT \"Temperature\"\n",
        );
        let overrides = parse_packet_file(
            "override.txt",
            "SELECT_TELEMETRY INST STATUS\n\
             LIMITS_RESPONSE example.rb\n",
        );
        apply_packet_overrides(
            &mut base.packets,
            overrides.overrides,
            &mut base.diagnostics,
        );
        assert_eq!(base.diagnostics.len(), 1, "{:?}", base.diagnostics);
        assert!(base.diagnostics[0].message.contains("no current item"));
        assert_eq!(base.diagnostics[0].location.line, 2);
    }

    #[test]
    fn processor_override_replaces_case_insensitive_name() {
        let mut base = parse_packet_file(
            "telemetry.txt",
            "TELEMETRY INST STATUS BIG_ENDIAN \"Status\"\n\
             APPEND_ITEM TEMP 8 UINT \"Temperature\"\n\
             PROCESSOR tempstat statistics_processor.rb TEMP 5\n",
        );
        let overrides = parse_packet_file(
            "override.txt",
            "SELECT_TELEMETRY INST STATUS\n\
             PROCESSOR TEMPSTAT statistics_processor.rb TEMP 10 RAW\n",
        );
        assert!(
            overrides.diagnostics.is_empty(),
            "{:?}",
            overrides.diagnostics
        );
        apply_packet_overrides(
            &mut base.packets,
            overrides.overrides,
            &mut base.diagnostics,
        );
        assert!(base.diagnostics.is_empty(), "{:?}", base.diagnostics);
        let processors = &base.packets[0].processors;
        assert_eq!(processors.len(), 1);
        assert_eq!(processors[0].name, "TEMPSTAT");
        assert_eq!(processors[0].arguments, ["TEMP", "10", "RAW"]);
        assert_eq!(processors[0].location.path, Path::new("override.txt"));
        assert_eq!(processors[0].location.line, 2);
    }

    #[test]
    fn reports_unsupported_erb_control_lines_instead_of_skipping_them() {
        let result = parse_packet_file(
            "telemetry.txt",
            "TELEMETRY INST STATUS BIG_ENDIAN \"Status\"\n\
             <% if @target_name == 'INST' %>\n\
             APPEND_ITEM VALUE 8 UINT \"Value\"\n\
             <% end %>\n",
        );
        assert_eq!(result.diagnostics.len(), 2);
        assert_eq!(result.diagnostics[0].location.line, 2);
        assert!(result.diagnostics[0]
            .message
            .contains("unsupported ERB control expression"));
        assert_eq!(result.diagnostics[1].location.line, 4);
        assert!(result.diagnostics[1]
            .message
            .contains("no matching supported loop"));
    }

    #[test]
    fn accepts_partial_renders_without_locals() {
        let render = parse_render("<%= render \"_common.txt\" %>")
            .expect("render expressions without locals should parse");
        assert_eq!(render.0, "_common.txt");
        assert!(render.1.is_empty());
    }

    #[test]
    fn expands_legacy_macro_appends_with_custom_name_format() {
        let result = parse_packet_file(
            "telemetry.txt",
            "TELEMETRY INST STARS BIG_ENDIAN \"Star values\"\n\
             MACRO_APPEND_START 1 2 \"%02d_%s\"\n\
             APPEND_ITEM STAR 8 UINT \"Star value\"\n\
             APPEND_ITEM TEMP 8 UINT \"Star temperature\"\n\
             MACRO_APPEND_END\n",
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        let packet = &result.packets[0];
        assert_eq!(
            packet
                .items
                .iter()
                .map(|item| item.name.as_str())
                .collect::<Vec<_>>(),
            ["01_STAR", "01_TEMP", "02_STAR", "02_TEMP"]
        );
        assert_eq!(
            packet
                .items
                .iter()
                .map(|item| item.bit_offset)
                .collect::<Vec<_>>(),
            [0, 8, 16, 24]
        );
        assert_eq!(packet.length_bits, 32);
    }

    #[test]
    fn diagnoses_unbalanced_legacy_macro_blocks() {
        let result = parse_packet_file(
            "telemetry.txt",
            "TELEMETRY INST STARS BIG_ENDIAN \"Star values\"\n\
             MACRO_APPEND_END\n",
        );
        assert_eq!(result.diagnostics.len(), 1);
        assert_eq!(result.diagnostics[0].location.line, 2);
        assert!(result.diagnostics[0]
            .message
            .contains("no preceding MACRO_APPEND_START"));
    }

    #[test]
    fn limits_persistence_checks_integer_boundaries() {
        assert_eq!(
            parse_limits_persistence(&i128::MIN.to_string()),
            Some(i128::MIN)
        );
        assert_eq!(
            parse_limits_persistence(&i128::MAX.to_string()),
            Some(i128::MAX)
        );
        assert_eq!(
            parse_limits_persistence("170141183460469231731687303715884105728"),
            None
        );
        assert_eq!(
            parse_limits_persistence("-170141183460469231731687303715884105729"),
            None
        );
        for value in ["0x_2", "1__0", "1_", "08", "0x", "+"] {
            assert_eq!(parse_limits_persistence(value), None, "{value}");
        }
    }

    #[test]
    fn limits_declarations_match_ruby_reference() {
        let cases: Vec<serde_json::Value> = serde_json::from_str(include_str!(
            "../../../corpus/golden/limits_diagnostics.json"
        ))
        .unwrap();
        assert_eq!(cases.len(), 64);
        for case in cases {
            let name = case["name"].as_str().unwrap();
            let result = parse_packet_file("limits.txt", case["source"].as_str().unwrap());
            if matches!(
                name,
                "hex_overflow"
                    | "decimal_overflow"
                    | "persistence_above_max"
                    | "persistence_below_min"
                    | "persistence_hex_overflow"
            ) {
                assert!(case["error"].is_null(), "{name}");
                if matches!(name, "hex_overflow" | "decimal_overflow") {
                    assert_eq!(case["limits"]["values"]["DEFAULT"][3], "Infinity", "{name}");
                } else {
                    let persistence = case["limits"]["persistence"].as_str().unwrap();
                    assert!(persistence.parse::<i128>().is_err(), "{name}");
                }
                let diagnostic = result
                    .diagnostics
                    .iter()
                    .find(|error| {
                        error
                            .message
                            .contains("invalid persistence, enable state, or thresholds")
                    })
                    .unwrap_or_else(|| panic!("{name}: {:?}", result.diagnostics));
                assert_eq!(diagnostic.location.line, 3, "{name}");
                assert_eq!(diagnostic.location.column, 5, "{name}");
                assert_eq!(diagnostic.location.path, Path::new("limits.txt"));
                continue;
            }
            if case["error"].is_null() {
                assert!(
                    result.diagnostics.is_empty(),
                    "{name}: {:?}",
                    result.diagnostics
                );
                let limits = &result.packets[0].items[0].limits[0];
                if name == "decimal_thresholds" {
                    assert_eq!(limits.thresholds[0], "-1000.0");
                    assert_eq!(
                        result.packets[0].items[0].source_statements[1].arguments[3],
                        "-1_000.0"
                    );
                }
                if name == "hex_fraction_thresholds" {
                    assert_eq!(limits.thresholds[0], "-7.75");
                    assert_eq!(
                        result.packets[0].items[0].source_statements[1].arguments[3],
                        "-0x1.fp2"
                    );
                }
                let actual = serde_json::json!({
                    "values": { &limits.name: limits.thresholds.iter().map(|value| value.parse::<f64>().unwrap()).collect::<Vec<_>>() },
                    "enabled": limits.enabled == "ENABLED",
                    "persistence": limits.persistence,
                });
                assert_eq!(actual, case["limits"], "{name}");
            } else {
                let expected = match name {
                    "nondefault_first" => "DEFAULT limits set must be defined first",
                    "bad_red_low"
                    | "equal_yellow"
                    | "bad_red_high"
                    | "threshold_numeric_order"
                    | "hex_order" => "yellow thresholds",
                    "green_outside" | "equal_green" | "green_numeric_order" | "hex_green_order" => {
                        "green thresholds"
                    }
                    "one_green"
                    | "invalid_number"
                    | "bad_enabled"
                    | "bad_persistence"
                    | "invalid_octal_persistence"
                    | "invalid_underscored_persistence"
                    | "threshold_double_underscore"
                    | "threshold_trailing_underscore"
                    | "threshold_exponent_underscore"
                    | "threshold_underscore_before_decimal"
                    | "threshold_underscore_after_decimal"
                    | "threshold_trailing_decimal"
                    | "threshold_decimal_exponent"
                    | "hex_fraction_without_exponent"
                    | "hex_fraction_separator"
                    | "hex_alphabetic_separator"
                    | "hex_missing_integer"
                    | "hex_missing_fraction"
                    | "hex_missing_exponent"
                    | "hex_bad_exponent"
                    | "hex_zero_multiple_points"
                    | "hex_zero_bad_exponent" => "invalid persistence, enable state, or thresholds",
                    "state_before_limits" => "items with STATE cannot define LIMITS",
                    "limits_before_state" => "items with LIMITS cannot define STATE",
                    "command_limits" => "LIMITS only applies to telemetry items",
                    _ => panic!("unexpected case: {name}"),
                };
                assert_eq!(
                    case["error"]["class"], "Cosmos::ConfigParser::Error",
                    "{name}"
                );
                let error = result
                    .diagnostics
                    .iter()
                    .find(|error| error.message.contains(expected))
                    .unwrap_or_else(|| panic!("{name}: {:?}", result.diagnostics));
                assert_eq!(error.location.path, Path::new("limits.txt"));
                assert_eq!(
                    error.location.line as u64,
                    case["error"]["line"].as_u64().unwrap(),
                    "{name}"
                );
                assert_eq!(error.location.column, 5, "{name}");
            }
        }
    }

    #[test]
    fn packet_diagnostics_compare_with_ruby_cases() {
        let cases: Vec<serde_json::Value> = serde_json::from_str(include_str!(
            "../../../corpus/golden/packet_diagnostic_cases.json"
        ))
        .expect("Ruby packet diagnostic cases");
        assert_eq!(cases.len(), 16);
        for case in cases {
            let name = case["name"].as_str().unwrap();
            let source = case["source"].as_str().unwrap();
            let mut parsed = parse_packet_file("invalid.txt", source);
            apply_packet_overrides(
                &mut parsed.packets,
                parsed.overrides,
                &mut parsed.diagnostics,
            );
            if name.starts_with("duplicate_") {
                assert!(case["error"].is_null());
                assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
                let packet = &parsed.packets[0];
                let mut items: Vec<_> = packet.items.iter().collect();
                items.sort_by_key(|item| item.bit_offset);
                let snapshot = serde_json::json!({
                    "length_bits": packet.length_bits,
                    "items": items.iter().map(|item| serde_json::json!({
                        "name": item.name.to_uppercase(),
                        "bit_offset": item.bit_offset,
                        "bit_size": item.bit_size,
                        "description": item.description,
                        "units": item.units.as_ref().map(|units| &units.abbreviation),
                        "units_full": item.units.as_ref().map(|units| &units.name),
                    })).collect::<Vec<_>>(),
                });
                assert_eq!(snapshot, case["packet"], "{name}");
                continue;
            }
            if name == "unterminated_item_quote" {
                assert!(case["error"].is_null(), "{name}");
                let error = parsed
                    .diagnostics
                    .iter()
                    .find(|diagnostic| diagnostic.message.contains("unterminated quoted string"))
                    .expect("malformed quote diagnostic");
                assert_eq!(error.location.path, Path::new("invalid.txt"));
                assert_eq!((error.location.line, error.location.column), (2, 26));
                assert!(parsed.packets[0]
                    .items
                    .iter()
                    .all(|item| item.name != "BAD"));
                continue;
            }
            assert_eq!(
                case["error"]["class"], "Cosmos::ConfigParser::Error",
                "{name}"
            );
            let line = case["error"]["line"].as_u64().unwrap() as usize;
            let expected = match name {
                "unknown_keyword" => "unknown packet keyword",
                "missing_item_arguments" => "item is missing a bit size",
                "invalid_bit_size" => "not a valid non-negative integer",
                "invalid_data_type" => "unknown packet data type",
                "invalid_byte_order" => "unknown byte order",
                "invalid_item_offset" => "not a valid integer",
                "missing_item_type" => "item is missing a data type",
                "unknown_item_keyword" => "unknown packet keyword",
                "modifier_without_item" => "UNITS has no current item",
                "missing_packet_arguments" => "packet declaration requires",
                "unknown_override_packet" => "override references unknown packet",
                _ => panic!("unexpected case: {name}"),
            };
            let diagnostic = parsed
                .diagnostics
                .iter()
                .find(|diagnostic| {
                    diagnostic.location.line == line && diagnostic.message.contains(expected)
                })
                .unwrap_or_else(|| panic!("{name}: {:?}", parsed.diagnostics));
            assert_eq!(diagnostic.severity, DiagnosticSeverity::Error);
            assert_eq!(diagnostic.location.path, Path::new("invalid.txt"));
            let source_line = source.lines().nth(line - 1).unwrap();
            assert_eq!(
                diagnostic.location.column,
                source_line
                    .chars()
                    .take_while(|character| character.is_whitespace())
                    .count()
                    + 1,
                "{name}"
            );
        }
    }

    #[test]
    fn configuration_diagnostics_match_ruby_reference() {
        use serde_json::Value;

        let cases: Vec<Value> = serde_json::from_str(include_str!(
            "../../../corpus/golden/configuration_diagnostics.json"
        ))
        .expect("Ruby configuration diagnostic cases");
        assert_eq!(cases.len(), 25);
        for case in cases {
            let name = case["name"].as_str().unwrap();
            let context = case["context"].as_str().unwrap();
            let source = case["source"].as_str().unwrap();
            if context == "packet" {
                let parsed = parse_packet_file("packet.txt", source);
                let expected = case["error"].clone();
                if expected.is_null() {
                    assert!(parsed.diagnostics.is_empty(), "{name}");
                } else {
                    let diagnostic = parsed
                        .diagnostics
                        .iter()
                        .find(|diagnostic| diagnostic.location.path == Path::new("packet.txt"))
                        .unwrap_or_else(|| panic!("{name}: {:?}", parsed.diagnostics));
                    assert_eq!(
                        diagnostic.location.line as u64,
                        expected["line"].as_u64().unwrap(),
                        "{name}"
                    );
                    assert_eq!(diagnostic.location.column, 3, "{name}");
                }
                continue;
            }

            let nonce = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let root = std::env::temp_dir().join(format!(
                "starweaves-config-diagnostics-{}-{nonce}-{name}",
                std::process::id()
            ));
            fs::create_dir_all(root.join("system")).unwrap();
            let source_path = match context {
                "system" => {
                    let path = root.join("system").join("system.txt");
                    fs::write(&path, source).unwrap();
                    path
                }
                "target" => {
                    fs::write(
                        root.join("system").join("system.txt"),
                        "DECLARE_TARGET TEST\n",
                    )
                    .unwrap();
                    let path = root.join("targets").join("TEST").join("target.txt");
                    fs::create_dir_all(path.parent().unwrap()).unwrap();
                    fs::write(&path, source).unwrap();
                    path
                }
                context if context.ends_with("_tool") => {
                    fs::write(root.join("system").join("system.txt"), "").unwrap();
                    let (directory, filename) = match context {
                        "launcher_tool" => ("launcher", "launcher.txt"),
                        "extractor_tool" => ("tlm_extractor", "extractor.txt"),
                        "table_tool" => ("table_manager", "table.txt"),
                        _ => panic!("unexpected tool context: {context}"),
                    };
                    let path = root.join("tools").join(directory).join(filename);
                    fs::create_dir_all(path.parent().unwrap()).unwrap();
                    fs::write(&path, source).unwrap();
                    path
                }
                _ => panic!("unexpected context: {context}"),
            };
            let loaded = load_project_model(&root);
            let relevant: Vec<_> = loaded
                .diagnostics
                .iter()
                .filter(|diagnostic| {
                    diagnostic.location.path == source_path
                        && !diagnostic.message.contains("SYSTEM META is missing")
                })
                .collect();
            if case["error"].is_null() {
                assert!(relevant.is_empty(), "{name}: {relevant:?}");
            } else {
                let expected_line = case["error"]["line"].as_u64().unwrap_or(1);
                let diagnostic = relevant
                    .iter()
                    .find(|diagnostic| diagnostic.location.line as u64 == expected_line)
                    .unwrap_or_else(|| panic!("{name}: {:?}", loaded.diagnostics));
                let message = match name {
                    "system_unknown_keyword" => "unknown system keyword",
                    "system_missing_port_value" => "invalid parameters for 'PORT'",
                    "system_invalid_port" => "not a valid port",
                    "target_unknown_keyword" => "unknown target keyword",
                    "target_missing_commands_file" => "invalid parameters for 'COMMANDS'",
                    "target_extra_mode_argument" => "invalid parameters for 'TLM_UNIQUE_ID_MODE'",
                    "tool_unknown_keyword" => "unknown tool keyword",
                    "tool_missing_title" => "invalid parameters for 'TITLE'",
                    "tool_invalid_columns" => "'NUM_COLUMNS' requires an integer argument",
                    "tool_invalid_font_size" => "'TOOL_FONT' requires an integer argument",
                    "launcher_tool_multitool_arity" | "launcher_tool_unbalanced_parameters" => {
                        "invalid parameters for 'TOOL'"
                    }
                    "launcher_tool_capture_without_predecessor" => {
                        "DONT_CAPTURE_IO must follow a TOOL"
                    }
                    "extractor_item_short" => "invalid parameters for 'ITEM'",
                    "extractor_item_invalid_type" => "unsupported ITEM value type",
                    "table_item_keyword" => "unknown tool keyword 'ITEM'",
                    "table_one_dimensional_extra" | "table_two_dimensional_short" => {
                        "invalid parameters for 'TABLE'"
                    }
                    _ => panic!("unexpected Ruby error: {name}"),
                };
                assert!(
                    diagnostic.message.contains(message),
                    "{name}: {diagnostic:?}"
                );
                let source_line = source.lines().nth(expected_line as usize - 1).unwrap();
                assert_eq!(
                    diagnostic.location.column,
                    source_line
                        .chars()
                        .take_while(|character| character.is_whitespace())
                        .count()
                        + 1,
                    "{name}"
                );
            }
            fs::remove_dir_all(&root).unwrap();
        }
    }

    #[test]
    fn generic_conversion_overrides_match_ruby() {
        let reference: serde_json::Value = serde_json::from_str(include_str!(
            "../../../corpus/golden/conversion_overrides.json"
        ))
        .unwrap();
        let source = reference["source"].as_str().unwrap();
        let (base, overrides) = source.split_once("SELECT_TELEMETRY").unwrap();
        let override_source = format!("SELECT_TELEMETRY{overrides}");
        for separate_files in [false, true] {
            let mut parsed = if separate_files {
                let mut parsed = parse_packet_file("base.txt", base);
                let extra = parse_packet_file("override.txt", &override_source);
                parsed.overrides.extend(extra.overrides);
                parsed.diagnostics.extend(extra.diagnostics);
                parsed
            } else {
                parse_packet_file("combined.txt", source)
            };
            apply_packet_overrides(
                &mut parsed.packets,
                parsed.overrides,
                &mut parsed.diagnostics,
            );
            assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
            let item = &parsed.packets[0].items[0];
            for (kind, expected) in [
                ("GENERIC_READ_CONVERSION", &reference["read"]),
                ("GENERIC_WRITE_CONVERSION", &reference["write"]),
            ] {
                let block = item
                    .generic_conversions
                    .iter()
                    .rev()
                    .find(|block| block.kind == kind)
                    .unwrap();
                let body = block
                    .body
                    .lines()
                    .map(str::trim)
                    .collect::<Vec<_>>()
                    .join("\n")
                    + "\n";
                assert_eq!(body, expected["body"].as_str().unwrap());
                assert_eq!(block.arguments[0], expected["type"].as_str().unwrap());
                assert_eq!(
                    block.arguments[1].parse::<u64>().unwrap(),
                    expected["size"].as_u64().unwrap()
                );
                assert_eq!(
                    block.location.path,
                    Path::new(if separate_files {
                        "override.txt"
                    } else {
                        "combined.txt"
                    })
                );
                assert!(block.end_location.is_some());
            }
            let custom = parsed.packets[0]
                .items
                .iter()
                .find(|item| item.name == "CUSTOM")
                .expect("custom conversion item");
            for (conversion, expected) in [
                (
                    custom
                        .conversions
                        .iter()
                        .find(|conversion| matches!(
                            conversion,
                            ConversionDefinition::NamedRead { arguments, .. }
                                if serde_json::json!(arguments) == reference["custom_read"]["arguments"]
                        ))
                        .expect("named read override"),
                    &reference["custom_read"],
                ),
                (
                    custom
                        .conversions
                        .iter()
                        .find(|conversion| matches!(
                            conversion,
                            ConversionDefinition::NamedWrite { arguments, .. }
                                if serde_json::json!(arguments) == reference["custom_write"]["arguments"]
                        ))
                        .expect("named write override"),
                    &reference["custom_write"],
                ),
            ] {
                let (name, arguments, location) = match conversion {
                    ConversionDefinition::NamedRead {
                        name,
                        arguments,
                        location,
                    }
                    | ConversionDefinition::NamedWrite {
                        name,
                        arguments,
                        location,
                    } => (name, arguments, location),
                    _ => panic!("expected named conversion"),
                };
                assert_eq!(name, "phase0_custom_conversion.rb");
                assert_eq!(
                    serde_json::json!(arguments),
                    expected["arguments"],
                    "{conversion:?}"
                );
                assert_eq!(
                    location.path,
                    Path::new(if separate_files {
                        "override.txt"
                    } else {
                        "combined.txt"
                    })
                );
            }
            let invalid = "SELECT_TELEMETRY INST STATUS\n  GENERIC_READ_CONVERSION_START UINT 8\n    value\n  GENERIC_READ_CONVERSION_END\n";
            let parsed = parse_packet_file("invalid-override.txt", invalid);
            let error = parsed
                .diagnostics
                .iter()
                .find(|error| {
                    error
                        .message
                        .contains("generic conversion block has no current item")
                })
                .unwrap();
            assert_eq!((error.location.line, error.location.column), (2, 3));
        }
    }

    #[test]
    fn duplicate_items_replace_the_earlier_definition() {
        let result = parse_packet_file(
            "telemetry.txt",
            "TELEMETRY INST STATUS BIG_ENDIAN \"Status\"\n\
             APPEND_ITEM VALUE 8 UINT \"First\"\n\
             APPEND_ITEM VALUE 8 UINT \"Second\"\n",
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        assert_eq!(result.packets[0].items.len(), 1);
        assert_eq!(result.packets[0].items[0].bit_offset, 8);
        assert_eq!(result.packets[0].length_bits, 16);
    }

    #[test]
    fn parses_item_constraints_states_limits_and_conversions() {
        let result = parse_packet_file(
            "telemetry.txt",
            "TELEMETRY INST STATUS BIG_ENDIAN \"Status\"\n\
             APPEND_ITEM TEMP 16 UINT \"Temperature\"\n\
               LIMITS DEFAULT 1 ENABLED -10 -5 5 10\n\
               POLY_READ_CONVERSION -100.0 0.00305\n\
               UNITS CELSIUS C\n\
               FORMAT_STRING \"%0.3f\"\n\
            APPEND_ITEM STATUS 8 UINT\n\
              STATE OK 0 GREEN\n\
             COMMAND INST SET BIG_ENDIAN \"Set value\"\n\
               APPEND_PARAMETER VALUE 8 UINT 0 10 5 \"Value\"\n",
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        let telemetry = &result.packets[0];
        let temp = &telemetry.items[0];
        assert_eq!(telemetry.items[1].states[0].name, "OK");
        assert_eq!(temp.limits[0].thresholds, ["-10", "-5", "5", "10"]);
        assert_eq!(temp.units.as_ref().unwrap().abbreviation, "C");
        assert_eq!(temp.format_string.as_deref(), Some("%0.3f"));
        assert!(matches!(
            temp.conversions[0],
            ConversionDefinition::PolynomialRead { .. }
        ));
        let command = &result.packets[1];
        assert_eq!(command.items[0].constraints.minimum.as_deref(), Some("0"));
        assert_eq!(command.items[0].constraints.maximum.as_deref(), Some("10"));
        assert_eq!(
            command.items[0].constraints.default_value.as_deref(),
            Some("5")
        );
    }

    #[test]
    fn rejects_non_numeric_conversion_coefficients() {
        let result = parse_packet_file(
            "telemetry.txt",
            "TELEMETRY INST STATUS BIG_ENDIAN \"Status\"\n\
             APPEND_ITEM VALUE 8 UINT \"Value\"\n\
               POLY_READ_CONVERSION 1 nope\n",
        );
        assert!(result
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.message.contains("non-numeric coefficient")));
    }

    #[test]
    fn rejects_invalid_parameter_ranges_and_defaults() {
        let result = parse_packet_file(
            "commands.txt",
            "COMMAND INST SET BIG_ENDIAN \"Set value\"\n\
             PARAMETER BAD_RANGE 0 8 UINT 10 1 4 \"Minimum exceeds maximum\"\n\
             PARAMETER BAD_DEFAULT 8 8 UINT 0 5 6 \"Default exceeds maximum\"\n\
             PARAMETER NEGATIVE 16 8 UINT -1 5 0 \"Negative unsigned range\"\n",
        );
        assert_eq!(result.diagnostics.len(), 3, "{:?}", result.diagnostics);
        assert!(result.diagnostics.iter().any(|diagnostic| {
            diagnostic
                .message
                .contains("minimum constraint exceeds maximum")
        }));
        assert!(result
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.message.contains("outside")));
        assert!(result
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.message.contains("unsigned")));
    }

    #[test]
    fn resolves_symbolic_numeric_constraints() {
        for (value, data_type, bits, expected) in [
            ("min", DataType::Int, 8, NumericConstraint::Integer(-128)),
            (
                "MAX",
                DataType::Int,
                64,
                NumericConstraint::Integer(i64::MAX.into()),
            ),
            (
                "-0x80000000000000000000000000000000",
                DataType::Int,
                128,
                NumericConstraint::Integer(i128::MIN),
            ),
            ("MIN", DataType::Uint, 64, NumericConstraint::Integer(0)),
            (
                "MAX",
                DataType::Uint,
                64,
                NumericConstraint::Integer(u64::MAX.into()),
            ),
            (
                "MAX_UINT64",
                DataType::Int,
                8,
                NumericConstraint::Integer(u64::MAX.into()),
            ),
            (
                "min_int16",
                DataType::Int,
                8,
                NumericConstraint::Integer(i16::MIN.into()),
            ),
            (
                "MIN",
                DataType::Float,
                32,
                NumericConstraint::Float(-3.402823e38),
            ),
            (
                "MAX_FLOAT64",
                DataType::Float,
                32,
                NumericConstraint::Float(f64::MAX),
            ),
            (
                "NEG_INFINITY",
                DataType::Float,
                64,
                NumericConstraint::Float(f64::NEG_INFINITY),
            ),
            (
                "pos_infinity",
                DataType::Float,
                64,
                NumericConstraint::Float(f64::INFINITY),
            ),
        ] {
            assert_eq!(
                resolve_numeric_constraint(value, data_type, bits),
                Ok(expected)
            );
        }
        for (value, data_type, bits) in [
            ("MAX_UNKNOWN", DataType::Int, 8),
            ("MIN_UINT08", DataType::Int, 8),
            ("MIN", DataType::Float, 16),
            ("MAX", DataType::Uint, 128),
            ("POS_INFINITY", DataType::Int, 64),
            ("MAX_FLOAT32", DataType::Int, 32),
            ("1e999", DataType::Float, 64),
        ] {
            assert!(
                resolve_numeric_constraint(value, data_type, bits).is_err(),
                "{value}"
            );
        }
    }

    #[test]
    fn validates_symbolic_constraints_with_exact_integer_precision_and_locations() {
        let result = parse_packet_file(
            "commands.txt",
            "COMMAND INST SET BIG_ENDIAN \"Set\"\n\
             PARAMETER GOOD 0 64 UINT MIN MAX_UINT64 MAX \"Good\"\n\
             PARAMETER TOO_LARGE 64 64 UINT 0 18446744073709551614 MAX_UINT64 \"Bad default\"\n\
             PARAMETER BAD_SYMBOL 128 8 INT MIN MAX 0 \"Bad symbol\"\n\
             MAXIMUM_VALUE MAX_NOPE\n\
             PARAMETER BAD_ORDER 136 8 INT MIN MAX 0 \"Bad order\"\n\
             MINIMUM_VALUE MAX_INT16\n\
             PARAMETER BAD_WIDTH 144 16 FLOAT MIN MAX 0 \"Bad float\"\n",
        );
        assert_eq!(result.diagnostics.len(), 4, "{:?}", result.diagnostics);
        for (line, message) in [
            (3, "outside"),
            (5, "unknown numeric constraint"),
            (7, "minimum constraint exceeds"),
            (8, "invalid FLOAT bit size"),
        ] {
            assert!(
                result
                    .diagnostics
                    .iter()
                    .any(|d| d.location.line == line && d.message.contains(message)),
                "missing {line}: {message}: {:?}",
                result.diagnostics
            );
        }
    }

    #[test]
    fn validates_symbolic_constraint_overrides() {
        let mut base = parse_packet_file(
            "commands.txt",
            "COMMAND INST SET BIG_ENDIAN \"Set\"\n\
             PARAMETER VALUE 0 8 UINT MIN MAX 0 \"Value\"\n",
        );
        let overrides = parse_packet_file(
            "overrides.txt",
            "SELECT_COMMAND INST SET\n\
             SELECT_PARAMETER VALUE\n\
             DEFAULT_VALUE MAX_UINT16\n",
        );
        assert!(
            overrides.diagnostics.is_empty(),
            "{:?}",
            overrides.diagnostics
        );
        apply_packet_overrides(
            &mut base.packets,
            overrides.overrides,
            &mut base.diagnostics,
        );
        assert_eq!(base.diagnostics.len(), 1, "{:?}", base.diagnostics);
        assert!(base.diagnostics[0].message.contains("outside"));
        assert_eq!(
            base.diagnostics[0].location.path,
            Path::new("overrides.txt")
        );
        assert_eq!(base.diagnostics[0].location.line, 3);
    }

    #[test]
    fn rejected_override_does_not_replace_effective_constraint_location() {
        let mut base = parse_packet_file(
            "commands.txt",
            "COMMAND INST SET BIG_ENDIAN\nPARAMETER VALUE 0 8 UINT 0 10 5\n",
        );
        let overrides = parse_packet_file(
            "overrides.txt",
            "SELECT_COMMAND INST SET\nSELECT_PARAMETER VALUE\n  MINIMUM_VALUE 20\n    MINIMUM_VALUE\n",
        );
        assert!(base.diagnostics.is_empty(), "{:?}", base.diagnostics);
        assert!(
            overrides.diagnostics.is_empty(),
            "{:?}",
            overrides.diagnostics
        );
        apply_packet_overrides(
            &mut base.packets,
            overrides.overrides,
            &mut base.diagnostics,
        );
        let diagnostic = base
            .diagnostics
            .iter()
            .find(|diagnostic| diagnostic.message.contains("minimum constraint exceeds"))
            .expect("reversed constraints");
        assert_eq!(diagnostic.location.path, Path::new("overrides.txt"));
        assert_eq!(
            (diagnostic.location.line, diagnostic.location.column),
            (3, 3)
        );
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

    #[test]
    fn loads_demo_and_install_project_models() {
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/fixtures/cosmos-4.5.2");

        for project_name in ["demo", "install"] {
            let loaded = load_project_model(fixture.join(project_name));
            assert!(
                loaded.diagnostics.is_empty(),
                "{project_name}: {:#?}",
                loaded.diagnostics
            );
            let project = loaded.project.expect("project model should load");
            assert!(!project.targets.is_empty());
            assert!(
                project
                    .config
                    .targets
                    .values()
                    .all(|target| target.path.as_ref().is_some_and(|path| path.is_file())),
                "{project_name}: every target model should resolve to a source file"
            );
        }

        let install = load_project_model(fixture.join("install"));
        let install_project = install.project.expect("install project should load");
        assert!(install_project
            .packets
            .iter()
            .any(|packet| packet.target == "SYSTEM" && packet.name == "META"));
        let system_meta_command = install_project
            .packets
            .iter()
            .find(|packet| {
                packet.target == "SYSTEM"
                    && packet.name == "META"
                    && packet.kind == PacketKind::Command
            })
            .expect("generated SYSTEM META command");
        assert_eq!(system_meta_command.origin, ModelOrigin::SystemMetaCommand);
        assert!(system_meta_command.disabled);
        assert!(system_meta_command.source_statements.is_empty());
        assert!(system_meta_command
            .items
            .iter()
            .all(|item| item.origin == ModelOrigin::Source));

        let demo = load_project_model(fixture.join("demo"));
        let demo_project = demo.project.expect("demo project should load");
        let api_golden_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/golden/server_api_responses.jsonl");
        let api_golden =
            fs::read_to_string(api_golden_path).expect("Ruby server API golden should load");
        let inst = demo_project.targets.get("INST").expect("INST target");
        let inst2 = demo_project
            .targets
            .get("INST2")
            .expect("INST2 alias target");
        assert!(
            inst.packets.iter().any(|packet| packet.name == "COLLECT"),
            "COLLECT packet should be loaded"
        );
        let command_names: HashSet<_> = inst
            .packets
            .iter()
            .filter(|packet| packet.kind == PacketKind::Command)
            .map(|packet| packet.name.as_str())
            .collect();
        assert_eq!(
            command_names,
            [
                "ABORT",
                "ARYCMD",
                "ASCIICMD",
                "CLEAR",
                "COLLECT",
                "FLTCMD",
                "SETPARAMS",
                "SLRPNLDEPLOY",
                "SLRPNLRESET",
            ]
            .into_iter()
            .collect()
        );
        let telemetry_names: HashSet<_> = inst
            .packets
            .iter()
            .filter(|packet| packet.kind == PacketKind::Telemetry)
            .map(|packet| packet.name.as_str())
            .collect();
        assert_eq!(
            telemetry_names,
            ["ADCS", "HEALTH_STATUS", "IMAGE", "MECH", "PARAMS"]
                .into_iter()
                .collect()
        );
        for packet in &inst.packets {
            let ruby_record = format!(
                "[\"{}\",\"{}\"]",
                packet.name,
                packet.description.as_deref().expect("packet description")
            );
            assert!(
                api_golden.contains(&ruby_record),
                "{} packet description differs from Ruby API baseline",
                packet.name
            );
        }
        assert!(
            inst.packets
                .iter()
                .flat_map(|packet| &packet.items)
                .any(|item| item.name == "CCSDSVER"),
            "rendered CCSDS items should be loaded"
        );
        assert!(
            inst.packets
                .iter()
                .find(|packet| packet.name == "MECH")
                .is_some_and(|packet| packet.items.iter().all(|item| item.name != "EXTRA")),
            "telemetry delete overrides should be applied"
        );
        assert!(
            inst.packets
                .iter()
                .find(|packet| packet.name == "MECH")
                .is_some_and(|packet| {
                    packet
                        .items
                        .iter()
                        .find(|item| item.name == "SLRPNL1")
                        .is_some_and(|item| {
                            item.source_statements
                                .iter()
                                .any(|statement| statement.keyword == "LIMITS")
                        })
                }),
            "selected item modifiers should remain attached to the item"
        );
        assert!(
            inst2
                .packets
                .iter()
                .any(|packet| packet.target == "INST2" && packet.name == "ADCS"),
            "target aliases should load their shared packet definitions"
        );
        let health_status = inst
            .packets
            .iter()
            .find(|packet| packet.name == "HEALTH_STATUS")
            .expect("health status packet");
        let received_time = health_status
            .items
            .iter()
            .find(|item| item.name == "RECEIVED_TIMESECONDS")
            .expect("generated reserved item");
        assert_eq!(received_time.origin, ModelOrigin::ReservedTelemetryItem);
        assert_eq!(received_time.location, health_status.location);
        assert!(received_time.source_statements.is_empty());
        assert_eq!(received_time.format_string.as_deref(), Some("%0.6f"));
        assert!(matches!(
            &received_time.conversions[..],
            [ConversionDefinition::NamedRead { name, .. }] if name == "ReceivedTimeSecondsConversion"
        ));
        for item in health_status
            .items
            .iter()
            .filter(|item| item.states.is_empty())
        {
            let ruby_record = format!(
                "[\"{}\",null,\"{}\"]",
                item.name,
                item.description.as_deref().expect("item description")
            );
            assert!(
                api_golden.contains(&ruby_record),
                "HEALTH_STATUS item {} description differs from Ruby API baseline",
                item.name
            );
        }
        let array = health_status
            .items
            .iter()
            .find(|item| item.name == "ARY")
            .expect("array telemetry item");
        assert_eq!(array.array_length, Some(10));
        assert_eq!(array.bit_size, 8);
        let temperature = health_status
            .items
            .iter()
            .find(|item| item.name == "TEMP1")
            .expect("temperature telemetry item");
        assert!(api_golden.contains("[\"TEMP1\",null,\"Temperature #1\"]"));
        assert_eq!(temperature.limits.len(), 2);
        assert_eq!(temperature.units.as_ref().unwrap().abbreviation, "C");
        assert_eq!(temperature.format_string.as_deref(), Some("%0.3f"));
        assert_eq!(temperature.conversions.len(), 2);
        let collect = inst
            .packets
            .iter()
            .find(|packet| packet.name == "COLLECT")
            .expect("collect command");
        let collect_type = collect
            .items
            .iter()
            .find(|item| item.name == "TYPE")
            .expect("collect type parameter");
        assert!(api_golden.contains(
            "[\"TYPE\",0,{\"NORMAL\":0,\"SPECIAL\":1},\"Collect type\",null,null,true,\"UINT\"]"
        ));
        assert_eq!(collect_type.constraints.default_value.as_deref(), Some("0"));
        assert_eq!(
            collect_type
                .states
                .iter()
                .map(|state| (state.name.as_str(), state.value.as_str()))
                .collect::<Vec<_>>(),
            [("NORMAL", "0"), ("SPECIAL", "1")]
        );
        assert!(collect_type.required);
        assert!(matches!(collect_type.data_type, DataType::Uint));
        let ascii_command = inst
            .packets
            .iter()
            .find(|packet| packet.name == "ASCIICMD")
            .expect("ASCII command");
        let string_parameter = ascii_command
            .items
            .iter()
            .find(|item| item.name == "STRING")
            .expect("ASCII string parameter");
        assert_eq!(
            string_parameter.constraints.default_value.as_deref(),
            Some("NOOP")
        );
        assert!(string_parameter.constraints.minimum.is_none());
        assert!(health_status
            .source_statements
            .iter()
            .any(|statement| statement.keyword == "LIMITS"));
        assert_eq!(demo_project.limits_groups.len(), 2);
        assert_eq!(demo_project.limits_groups[1].items.len(), 2);
        assert!(
            demo_project.packets.iter().all(|packet| {
                packet.location.line > 0
                    && packet.location.path.is_file()
                    && packet
                        .items
                        .iter()
                        .all(|item| item.location.line > 0 && item.location.path.is_file())
            }),
            "every loaded packet should have a source location"
        );
    }
}

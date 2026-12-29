//! Project discovery and source-located configuration parsing.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceLocation {
    pub path: PathBuf,
    pub line: usize,
    pub column: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: DiagnosticSeverity,
    pub message: String,
    pub location: SourceLocation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiagnosticSeverity {
    Error,
    Warning,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigStatement {
    pub keyword: String,
    pub arguments: Vec<String>,
    pub quoted_arguments: Vec<bool>,
    pub location: SourceLocation,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConfigDocument {
    pub statements: Vec<ConfigStatement>,
    pub diagnostics: Vec<Diagnostic>,
    pub generic_blocks: Vec<RawConfigBlock>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawConfigBlock {
    pub kind: String,
    pub arguments: Vec<String>,
    pub body: String,
    pub location: SourceLocation,
    pub end_location: Option<SourceLocation>,
}

fn first_column(line: &str) -> usize {
    line.chars()
        .take_while(|character| character.is_whitespace())
        .count()
        + 1
}

pub fn parse_document(path: impl AsRef<Path>, source: &str) -> ConfigDocument {
    let path = path.as_ref();
    let mut document = ConfigDocument::default();
    let mut generic_block: Option<RawConfigBlock> = None;

    for (line_index, source_line) in source.lines().enumerate() {
        let line_number = line_index + 1;
        if let Some(block) = &mut generic_block {
            let end_keyword = format!("{}_END", block.kind);
            if source_line.split_whitespace().next() == Some(end_keyword.as_str()) {
                block.end_location = Some(SourceLocation {
                    path: path.to_path_buf(),
                    line: line_number,
                    column: first_column(source_line),
                });
                document
                    .generic_blocks
                    .push(generic_block.take().expect("active block exists"));
            } else {
                block.body.push_str(source_line);
                block.body.push('\n');
                continue;
            }
        }

        if source_line.trim_start().starts_with('#') {
            continue;
        }

        let line = source_line;
        if let Some(start) = line.find("<%") {
            document.diagnostics.push(error(
                if line[start..].starts_with("<%=") && !line[start + 3..].contains("%>") {
                    "unterminated ERB expression"
                } else if line[start..].starts_with("<%=") {
                    "unsupported ERB expression"
                } else {
                    "unsupported ERB control expression"
                },
                SourceLocation {
                    path: path.to_path_buf(),
                    line: line_number,
                    column: line[..start].chars().count() + 1,
                },
            ));
            continue;
        }

        let trimmed = line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }

        let mut tokens = Vec::new();
        let mut quoted = Vec::new();
        let mut malformed = false;
        let mut index = first_column(line) - 1;
        let chars: Vec<char> = line.chars().collect();

        while index < chars.len() {
            while index < chars.len() && chars[index].is_whitespace() {
                index += 1;
            }
            if index >= chars.len() || chars[index] == '#' {
                break;
            }

            let start = index;
            let quote = if chars[index] == '"' || chars[index] == '\'' {
                Some(chars[index])
            } else {
                None
            };

            if let Some(quote) = quote {
                index += 1;
                let mut value = String::new();
                let mut closed = false;
                let mut escaped = false;

                while index < chars.len() {
                    let character = chars[index];
                    index += 1;
                    if escaped {
                        value.push(character);
                        escaped = false;
                    } else if character == '\\' {
                        escaped = true;
                    } else if character == quote {
                        closed = true;
                        break;
                    } else {
                        value.push(character);
                    }
                }

                if !closed {
                    document.diagnostics.push(Diagnostic {
                        severity: DiagnosticSeverity::Error,
                        message: "unterminated quoted string".to_string(),
                        location: SourceLocation {
                            path: path.to_path_buf(),
                            line: line_number,
                            column: start + 1,
                        },
                    });
                    malformed = true;
                    break;
                }
                tokens.push(value);
                quoted.push(true);
            } else {
                while index < chars.len() && !chars[index].is_whitespace() && chars[index] != '#' {
                    index += 1;
                }
                tokens.push(chars[start..index].iter().collect());
                quoted.push(false);
            }
        }

        if malformed {
            continue;
        }
        if let Some(keyword) = tokens.first() {
            if matches!(
                keyword.as_str(),
                "GENERIC_READ_CONVERSION_START" | "GENERIC_WRITE_CONVERSION_START"
            ) {
                generic_block = Some(RawConfigBlock {
                    arguments: tokens[1..].to_vec(),
                    kind: keyword
                        .strip_suffix("_START")
                        .unwrap_or(keyword)
                        .to_string(),
                    body: String::new(),
                    location: SourceLocation {
                        path: path.to_path_buf(),
                        line: line_number,
                        column: first_column(line),
                    },
                    end_location: None,
                });
            }
            document.statements.push(ConfigStatement {
                keyword: keyword.clone(),
                arguments: tokens[1..].to_vec(),
                quoted_arguments: quoted[1..].to_vec(),
                location: SourceLocation {
                    path: path.to_path_buf(),
                    line: line_number,
                    column: first_column(line),
                },
            });
        }
    }

    if let Some(block) = generic_block {
        document.diagnostics.push(Diagnostic {
            severity: DiagnosticSeverity::Error,
            message: format!("unterminated {} conversion block", block.kind),
            location: block.location.clone(),
        });
        document.generic_blocks.push(block);
    }

    document
}

fn error(message: impl Into<String>, location: SourceLocation) -> Diagnostic {
    Diagnostic {
        severity: DiagnosticSeverity::Error,
        message: message.into(),
        location,
    }
}

fn arity(statement: &ConfigStatement, minimum: usize, maximum: Option<usize>) -> bool {
    statement.arguments.len() >= minimum
        && maximum.map_or(true, |maximum| statement.arguments.len() <= maximum)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetDeclaration {
    pub name: String,
    pub substitute_name: Option<String>,
    pub filename: Option<String>,
    pub location: SourceLocation,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemConfig {
    pub path: PathBuf,
    pub targets: Vec<TargetDeclaration>,
    pub statements: Vec<ConfigStatement>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetConfig {
    pub name: String,
    pub original_name: String,
    pub path: Option<PathBuf>,
    pub directory: PathBuf,
    pub location: SourceLocation,
    pub origin: TargetOrigin,
    pub command_files: Vec<String>,
    pub telemetry_files: Vec<String>,
    pub statements: Vec<ConfigStatement>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TargetOrigin {
    Configured,
    Implicit { location: SourceLocation },
}

fn target_without_file(
    name: &str,
    original_name: &str,
    directory: PathBuf,
    location: SourceLocation,
    origin: TargetOrigin,
) -> TargetConfig {
    TargetConfig {
        name: name.to_string(),
        original_name: original_name.to_string(),
        path: None,
        directory,
        location,
        origin,
        command_files: Vec::new(),
        telemetry_files: Vec::new(),
        statements: Vec::new(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolConfig {
    pub name: String,
    pub target: Option<String>,
    pub path: PathBuf,
    pub statements: Vec<ConfigStatement>,
    pub generic_blocks: Vec<RawConfigBlock>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectConfig {
    pub root: PathBuf,
    pub system: SystemConfig,
    pub targets: HashMap<String, TargetConfig>,
    pub target_order: Vec<String>,
    pub tools: Vec<ToolConfig>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectLoad {
    pub project: Option<ProjectConfig>,
    pub diagnostics: Vec<Diagnostic>,
}

fn read_document(path: &Path, diagnostics: &mut Vec<Diagnostic>) -> ConfigDocument {
    match fs::read_to_string(path) {
        Ok(source) => parse_document(path, &source),
        Err(exception) => {
            diagnostics.push(error(
                format!("cannot read configuration file: {exception}"),
                SourceLocation {
                    path: path.to_path_buf(),
                    line: 1,
                    column: 1,
                },
            ));
            ConfigDocument::default()
        }
    }
}

fn parse_render_include(line: &str) -> Option<String> {
    let expression = line
        .trim()
        .strip_prefix("<%=")?
        .strip_suffix("%>")?
        .trim()
        .strip_prefix("render")?
        .trim_start();
    let quote = expression.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let include = expression[1..].split_once(quote)?.0;
    let suffix = &expression[include.len() + 2..];
    suffix.trim().is_empty().then(|| include.to_string())
}

pub fn is_partial_render_path(path: &str) -> bool {
    Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with('_'))
}

fn read_tool_document(path: &Path) -> ConfigDocument {
    fn read(
        path: &Path,
        stack: &mut Vec<PathBuf>,
        include_location: Option<SourceLocation>,
    ) -> ConfigDocument {
        let source = match fs::read_to_string(path) {
            Ok(source) => source,
            Err(exception) => {
                return ConfigDocument {
                    diagnostics: vec![error(
                        format!(
                            "cannot read configuration file '{}': {exception}",
                            path.display()
                        ),
                        include_location.unwrap_or_else(|| SourceLocation {
                            path: path.to_path_buf(),
                            line: 1,
                            column: 1,
                        }),
                    )],
                    ..ConfigDocument::default()
                };
            }
        };

        stack.push(path.to_path_buf());
        let mut includes = Vec::new();
        let mut lines: Vec<String> = source.lines().map(str::to_string).collect();
        for (index, line) in lines.iter_mut().enumerate() {
            if let Some(include) = parse_render_include(line) {
                includes.push((index + 1, first_column(line), include));
                line.clear();
            }
        }

        let mut document = parse_document(path, &lines.join("\n"));
        for (line_number, column, include) in includes {
            if !is_partial_render_path(&include) {
                document.diagnostics.push(error(
                    format!("partial name '{include}' must begin with an underscore"),
                    SourceLocation {
                        path: path.to_path_buf(),
                        line: line_number,
                        column,
                    },
                ));
                continue;
            }
            let include_path = path
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .join(include);
            let recursive = stack.contains(&include_path)
                || fs::canonicalize(&include_path).is_ok_and(|included| {
                    stack
                        .iter()
                        .any(|entry| fs::canonicalize(entry).is_ok_and(|entry| entry == included))
                });
            if recursive {
                document.diagnostics.push(error(
                    "recursive tool partial include",
                    SourceLocation {
                        path: path.to_path_buf(),
                        line: line_number,
                        column,
                    },
                ));
                continue;
            }

            let partial = read(
                &include_path,
                stack,
                Some(SourceLocation {
                    path: path.to_path_buf(),
                    line: line_number,
                    column,
                }),
            );
            let insertion_index = document
                .statements
                .iter()
                .position(|statement| statement.location.line > line_number)
                .unwrap_or(document.statements.len());
            document
                .statements
                .splice(insertion_index..insertion_index, partial.statements);
            document.diagnostics.extend(partial.diagnostics);
            document.generic_blocks.extend(partial.generic_blocks);
        }
        stack.pop();
        document
    }

    read(path, &mut Vec::new(), None)
}

fn is_known_system_keyword(keyword: &str) -> bool {
    matches!(
        keyword,
        "DECLARE_TARGET"
            | "DECLARE_GEM_TARGET"
            | "DECLARE_GEM_MULTI_TARGET"
            | "AUTO_DECLARE_TARGETS"
            | "LISTEN_HOST"
            | "CONNECT_HOST"
            | "PORT"
            | "DEFAULT_PACKET_LOG_WRITER"
            | "DEFAULT_PACKET_LOG_READER"
            | "PATH"
            | "ALLOW_ACCESS"
            | "ENABLE_SOUND"
            | "ENABLE_DNS"
            | "DISABLE_DNS"
            | "STALENESS_SECONDS"
            | "META_INIT"
            | "ADD_HASH_FILE"
            | "ADD_MD5_FILE"
            | "HASHING_ALGORITHM"
            | "CLASSIFICATION"
            | "ALLOW_ROUTER_COMMANDING"
            | "ALLOW_HOST"
            | "ALLOW_ORIGIN"
            | "TIME_ZONE_UTC"
            | "TLM_UNIQUE_ID_MODE"
            | "CMD_UNIQUE_ID_MODE"
            | "IGNORE_ITEM"
            | "IGNORE_PARAMETER"
            | "REQUIRE"
            | "COMMANDS"
            | "TELEMETRY"
            | "X_CSRF_TOKEN"
    )
}

fn validate_system(document: &mut ConfigDocument, diagnostics: &mut Vec<Diagnostic>) {
    for statement in &document.statements {
        let valid = match statement.keyword.as_str() {
            "DECLARE_TARGET" => arity(statement, 1, Some(3)),
            "DECLARE_GEM_TARGET" => arity(statement, 1, Some(3)),
            "DECLARE_GEM_MULTI_TARGET" => arity(statement, 2, Some(4)),
            "AUTO_DECLARE_TARGETS" => arity(statement, 0, Some(0)) || arity(statement, 2, Some(2)),
            "LISTEN_HOST" | "CONNECT_HOST" => arity(statement, 2, Some(2)),
            "PORT" => arity(statement, 2, Some(2)),
            "DEFAULT_PACKET_LOG_WRITER" | "DEFAULT_PACKET_LOG_READER" => arity(statement, 1, None),
            "PATH" => arity(statement, 2, Some(2)),
            "ALLOW_ACCESS" | "META_INIT" | "ADD_HASH_FILE" | "ADD_MD5_FILE"
            | "HASHING_ALGORITHM" | "ALLOW_HOST" | "ALLOW_ORIGIN" | "STALENESS_SECONDS"
            | "X_CSRF_TOKEN" => arity(statement, 1, Some(1)),
            "ENABLE_SOUND"
            | "ENABLE_DNS"
            | "DISABLE_DNS"
            | "ALLOW_ROUTER_COMMANDING"
            | "TIME_ZONE_UTC"
            | "TLM_UNIQUE_ID_MODE"
            | "CMD_UNIQUE_ID_MODE" => arity(statement, 0, Some(0)),
            "CLASSIFICATION" => arity(statement, 2, Some(4)),
            "IGNORE_ITEM" | "IGNORE_PARAMETER" | "REQUIRE" | "COMMANDS" | "TELEMETRY" => {
                arity(statement, 1, Some(1))
            }
            _ => false,
        };

        if !is_known_system_keyword(&statement.keyword) {
            diagnostics.push(error(
                format!("unknown system keyword '{}'", statement.keyword),
                statement.location.clone(),
            ));
        } else if !valid {
            diagnostics.push(error(
                format!("invalid parameters for '{}'", statement.keyword),
                statement.location.clone(),
            ));
        }

        if statement.keyword == "PORT" {
            if let Some(value) = statement.arguments.get(1) {
                if !is_ruby_integer(value) {
                    diagnostics.push(error(
                        format!("'{value}' is not a valid port"),
                        statement.location.clone(),
                    ));
                }
            }
        }
    }
    diagnostics.append(&mut document.diagnostics);
}

fn is_ruby_integer(value: &str) -> bool {
    let value = value.trim();
    let unsigned = value.strip_prefix(['+', '-']).unwrap_or(value);
    let (radix, digits) = if let Some(digits) = unsigned
        .strip_prefix("0x")
        .or_else(|| unsigned.strip_prefix("0X"))
    {
        (16, digits)
    } else if let Some(digits) = unsigned
        .strip_prefix("0b")
        .or_else(|| unsigned.strip_prefix("0B"))
    {
        (2, digits)
    } else if let Some(digits) = unsigned
        .strip_prefix("0o")
        .or_else(|| unsigned.strip_prefix("0O"))
    {
        (8, digits)
    } else if let Some(digits) = unsigned
        .strip_prefix("0d")
        .or_else(|| unsigned.strip_prefix("0D"))
    {
        (10, digits)
    } else if unsigned.len() > 1 && unsigned.starts_with('0') {
        (8, unsigned)
    } else {
        (10, unsigned)
    };
    let mut previous_digit = false;
    let mut found_digit = false;
    for character in digits.chars() {
        if character == '_' && previous_digit {
            previous_digit = false;
            continue;
        }
        let Some(digit) = character.to_digit(radix) else {
            return false;
        };
        previous_digit = true;
        found_digit = true;
        if digit >= radix {
            return false;
        }
    }
    found_digit && previous_digit
}

fn parse_system(path: &Path, document: ConfigDocument) -> (SystemConfig, Vec<Diagnostic>) {
    let mut diagnostics = Vec::new();
    let mut document = document;
    validate_system(&mut document, &mut diagnostics);

    let mut targets = Vec::new();
    for statement in &document.statements {
        if statement.keyword == "DECLARE_TARGET" {
            let Some(name) = statement.arguments.first() else {
                continue;
            };
            targets.push(TargetDeclaration {
                name: name.clone(),
                substitute_name: statement
                    .arguments
                    .get(1)
                    .filter(|value| {
                        !value.is_empty()
                            && !value.eq_ignore_ascii_case("nil")
                            && !value.eq_ignore_ascii_case("null")
                    })
                    .cloned(),
                filename: statement
                    .arguments
                    .get(2)
                    .filter(|value| {
                        !value.is_empty()
                            && !value.eq_ignore_ascii_case("nil")
                            && !value.eq_ignore_ascii_case("null")
                    })
                    .cloned(),
                location: statement.location.clone(),
            });
        }
    }

    (
        SystemConfig {
            path: path.to_path_buf(),
            targets,
            statements: document.statements,
        },
        diagnostics,
    )
}

fn is_known_target_keyword(keyword: &str) -> bool {
    matches!(
        keyword,
        "REQUIRE"
            | "IGNORE_PARAMETER"
            | "IGNORE_ITEM"
            | "COMMANDS"
            | "TELEMETRY"
            | "AUTO_SCREEN_SUBSTITUTE"
            | "CMD_UNIQUE_ID_MODE"
            | "TLM_UNIQUE_ID_MODE"
    )
}

fn parse_target(
    name: &str,
    original_name: &str,
    directory: &Path,
    path: &Path,
    document: ConfigDocument,
) -> (TargetConfig, Vec<Diagnostic>) {
    let mut diagnostics = Vec::new();
    let mut command_files = Vec::new();
    let mut telemetry_files = Vec::new();

    for statement in &document.statements {
        let valid = match statement.keyword.as_str() {
            "REQUIRE" | "IGNORE_PARAMETER" | "IGNORE_ITEM" => arity(statement, 1, Some(1)),
            "COMMANDS" | "TELEMETRY" => arity(statement, 1, Some(1)),
            "AUTO_SCREEN_SUBSTITUTE" | "CMD_UNIQUE_ID_MODE" => arity(statement, 0, Some(0)),
            "TLM_UNIQUE_ID_MODE" => arity(statement, 0, Some(0)),
            _ => false,
        };

        if !is_known_target_keyword(&statement.keyword) {
            diagnostics.push(error(
                format!("unknown target keyword '{}'", statement.keyword),
                statement.location.clone(),
            ));
        } else if !valid {
            diagnostics.push(error(
                format!("invalid parameters for '{}'", statement.keyword),
                statement.location.clone(),
            ));
        }

        if statement.keyword == "COMMANDS" {
            command_files.extend(statement.arguments.iter().cloned());
        } else if statement.keyword == "TELEMETRY" {
            telemetry_files.extend(statement.arguments.iter().cloned());
        }
    }
    diagnostics.extend(document.diagnostics);

    (
        TargetConfig {
            name: name.to_string(),
            original_name: original_name.to_string(),
            path: Some(path.to_path_buf()),
            directory: directory.to_path_buf(),
            location: SourceLocation {
                path: path.to_path_buf(),
                line: 1,
                column: 1,
            },
            origin: TargetOrigin::Configured,
            command_files,
            telemetry_files,
            statements: document.statements,
        },
        diagnostics,
    )
}

fn is_known_tool_keyword(keyword: &str) -> bool {
    matches!(
        keyword,
        "TITLE"
            | "PACKET_LOG_WRITER"
            | "INTERFACE_TARGET"
            | "INTERFACE"
            | "TARGET"
            | "DISABLE_DISCONNECT"
            | "DONT_CONNECT"
            | "DONT_RECONNECT"
            | "RECONNECT_DELAY"
            | "LOG_RAW"
            | "DONT_LOG"
            | "LOG"
            | "AUTO_INTERFACE_TARGETS"
            | "ROUTER"
            | "ROUTE"
            | "OPTION"
            | "BACKGROUND_TASK"
            | "STOPPED"
            | "COLLECT_METADATA"
            | "AUTO_TARGETS"
            | "GROUP"
            | "GROUP_SCREEN"
            | "NEW_COLUMN"
            | "AUTO_TARGET"
            | "SCREEN"
            | "SHOW_ON_STARTUP"
            | "ADD_SHOW_ON_STARTUP"
            | "AUTO_TARGET_COMPONENTS"
            | "TARGET_COMPONENT"
            | "COMPONENT"
            | "AUTO_START"
            | "AUTO_CYCLE_LOGS"
            | "ALLOW_DEBUG"
            | "ABORT_TESTING_AFTER_ERROR"
            | "BREAK_LOOP_AFTER_ERROR"
            | "CONTINUE_TEST_CASE_AFTER_ERROR"
            | "CREATE_DATA_PACKAGE"
            | "DONT_CAPTURE_IO"
            | "LOOP_TESTING"
            | "PAUSE_ON_ERROR"
            | "LOAD_UTILITY"
            | "OPERATOR_NAME"
            | "MANUAL"
            | "EXPORTER"
            | "CMD_SECTION"
            | "TLM_SECTION"
            | "PAGE"
            | "SECTION"
            | "SECTIONHEADER"
            | "NO_PDF"
            | "PDF_COVER"
            | "PDF_HEADER"
            | "PDF_FOOTER"
            | "PDF_BOTTOM_MARGIN"
            | "PDF_TOP_MARGIN"
            | "PDF_SIDE_MARGIN"
            | "PDF_TOC"
            | "TARGET_PAGES"
            | "TOOL"
            | "TOOL_FONT"
            | "DELAY"
            | "MULTITOOL_START"
            | "MULTITOOL_END"
            | "AUTO_GEM_TOOLS"
            | "GLOBAL_SETTING"
            | "SETTING"
            | "SUBSETTING"
            | "TABLE"
            | "TABLEFILE"
            | "PACKET"
            | "HIDDEN"
            | "UNEDITABLE"
            | "NUM_COLUMNS"
            | "FORMAT_STRING"
            | "FORMATVALUE"
            | "FORMATFONTVALUE"
            | "LABELFORMATVALUE"
            | "LABEL"
            | "LABEL_FONT"
            | "LABELVALUE"
            | "LABELVALUEDESC"
            | "LABELVALUELIMITSBAR"
            | "LABELVALUELIMITSCOLUMN"
            | "LABELVALUERANGEBAR"
            | "LABELVALUERANGECOLUMN"
            | "LABELPROGRESSBAR"
            | "LABELTRENDLIMITSBAR"
            | "VALUELIMITSBAR"
            | "VALUELIMITSCOLUMN"
            | "VALUERANGEBAR"
            | "VALUERANGECOLUMN"
            | "RANGEBAR"
            | "RANGECOLUMN"
            | "LIMITSBAR"
            | "LIMITSCOLOR"
            | "LIMITSCOLUMN"
            | "LINEGRAPH"
            | "LINE_DELAY"
            | "TIMEGRAPH"
            | "CANVAS"
            | "CANVASDOT"
            | "CANVASIMAGE"
            | "CANVASIMAGEVALUE"
            | "CANVASLABEL"
            | "CANVASLABELVALUE"
            | "CANVASLINE"
            | "CANVASLINEVALUE"
            | "BUTTON"
            | "BACKGROUNDBUTTON"
            | "SCREENSHOTBUTTON"
            | "TEXTBOX"
            | "LED"
            | "SPACER"
            | "DIVIDER"
            | "VERTICAL"
            | "VERTICALBOX"
            | "HORIZONTAL"
            | "HORIZONTALBOX"
            | "SCROLLWINDOW"
            | "TABBOOK"
            | "TABITEM"
            | "MATRIXBYCOLUMNS"
            | "NAMED_WIDGET"
            | "L"
            | "T"
            | "ARRAY"
            | "VALUE"
            | "END"
            | "APPEND_ITEM"
            | "APPEND_ARRAY_ITEM"
            | "APPEND_PARAMETER"
            | "APPEND_ID_ITEM"
            | "APPEND_ID_PARAMETER"
            | "ARRAY_PARAMETER"
            | "ITEM"
            | "PARAMETER"
            | "ID_ITEM"
            | "ID_PARAMETER"
            | "STATE"
            | "LIMITS"
            | "LIMITS_RESPONSE"
            | "UNITS"
            | "OVERFLOW"
            | "OVERLAP"
            | "READ_CONVERSION"
            | "WRITE_CONVERSION"
            | "POLY_READ_CONVERSION"
            | "POLY_WRITE_CONVERSION"
            | "GENERIC_WRITE_CONVERSION_START"
            | "GENERIC_WRITE_CONVERSION_END"
            | "GENERIC_READ_CONVERSION_START"
            | "GENERIC_READ_CONVERSION_END"
            | "SEG_POLY_READ_CONVERSION"
            | "SEG_POLY_WRITE_CONVERSION"
            | "ALLOW_SHORT"
            | "MINIMUM_VALUE"
            | "MAXIMUM_VALUE"
            | "META"
            | "PROCESSOR"
            | "REQUIRED"
            | "HAZARDOUS"
            | "SELECT_ITEM"
            | "SELECT_PARAMETER"
            | "SELECT_TELEMETRY"
            | "SELECT_COMMAND"
            | "DELETE_ITEM"
            | "DELETE_PARAMETER"
            | "DEFAULT_VALUE"
            | "DESCRIPTION"
            | "DISABLED"
            | "DISABLE_MESSAGES"
            | "COMMAND"
            | "TELEMETRY"
            | "REQUIRE"
            | "IGNORE_ITEM"
            | "IGNORE_PARAMETER"
            | "COMMANDS"
            | "AUTO_SCREEN_SUBSTITUTE"
            | "ANALYSIS"
            | "ANALYSIS_SAMPLES"
            | "AVG"
            | "B"
            | "BACKCOLOR"
            | "BORDERCOLOR"
            | "BOUNDS"
            | "CENTER"
            | "CHECKED"
            | "COLOR"
            | "COLORBLIND"
            | "COLOR_BLIND"
            | "CONVERTED"
            | "CTS_TIMEOUT"
            | "DART_REDUCED_TYPE"
            | "DART_REDUCTION"
            | "DATA_OBJECT"
            | "DAY"
            | "DELIMITER"
            | "DISABLE_TEST_GROUP_START"
            | "DISABLE_TEST_SUITE_START"
            | "DONT_OUTPUT_FILENAMES"
            | "DOWNSAMPLE_SECONDS"
            | "ENABLE_AGING"
            | "EXPANDING"
            | "FALSE"
            | "FILL_DOWN"
            | "FIXED"
            | "FORMATTED"
            | "FORMATTED_TIME_ITEM"
            | "FULL_COLUMN_NAMES"
            | "G"
            | "GLOBAL_SUBSETTING"
            | "GRAY_RATE"
            | "GREY_RATE"
            | "HEIGHT"
            | "HORIZONTAL_LINE"
            | "HOUR"
            | "IGNORE"
            | "IGNORED"
            | "IGNORE_OPERATIONAL_LIMITS"
            | "IGNORE_PACKET"
            | "IGNORE_STALE"
            | "IGNORE_TEST"
            | "IGNORE_TEST_SUITE"
            | "ITEM_ARRAY_INDEX"
            | "LAUNCH"
            | "LAUNCH_GEM"
            | "LAUNCH_TERMINAL"
            | "LOG_STORED"
            | "MANUAL_X_AXIS_SCALE"
            | "MANUAL_X_GRID_LINE_SCALE"
            | "MANUAL_Y_AXIS_SCALE"
            | "MANUAL_Y_GRID_LINE_SCALE"
            | "MARGIN"
            | "MATLAB_HEADER"
            | "MAX"
            | "MAXIMUM"
            | "MAX_VALUE"
            | "MIN"
            | "MINIMUM"
            | "MINIMUMEXPANDING"
            | "MINUTE"
            | "MIN_GRAY"
            | "MIN_GREY"
            | "MIN_VALUE"
            | "MONITOR_LIMITS"
            | "NONE"
            | "ORIENTATION"
            | "PACKET_TIMEFORMATTED"
            | "PACKET_TIMESECONDS"
            | "PADDING"
            | "PAUSE_ON_RED"
            | "PLOT"
            | "POINTS_PLOTTED"
            | "POINTS_SAVED"
            | "POINT_SIZE"
            | "POSITION"
            | "PREFERRED"
            | "PROTOCOL"
            | "R"
            | "RAW"
            | "RECEIVED_COUNT"
            | "RECEIVED_TIMEFORMATTED"
            | "RECEIVED_TIMESECONDS"
            | "REFRESH_RATE_HZ"
            | "REQUIRE_UTILITY"
            | "RESULTS_WRITER"
            | "ROTATION_X"
            | "ROTATION_Y"
            | "ROTATION_Z"
            | "ROUTER_LOG_RAW"
            | "SECONDS_PLOTTED"
            | "SELECT_TABLE"
            | "SHARE_COLUMN"
            | "SHARE_COLUMNS"
            | "SHOW_ABS_X_GRID_LABELS"
            | "SHOW_LEGEND"
            | "SHOW_LIMITS_LINES"
            | "SHOW_LINES"
            | "SHOW_X_GRID_LINES"
            | "SHOW_Y_GRID_LINES"
            | "STAY_ON_TOP"
            | "STDDEV"
            | "STL_FILE"
            | "TAB"
            | "TEXT"
            | "TEXTALIGN"
            | "TEXTCOLOR"
            | "TEXTURE_MAPPED_SPHERE"
            | "TIME_ITEM"
            | "TIP_TEXT"
            | "TRUE"
            | "UNCHECKED"
            | "UNIQUE_IGNORE"
            | "UNIQUE_ONLY"
            | "UNIX_EPOCH_X_VALUES"
            | "UTC_TIME"
            | "VALUE_EQ"
            | "VALUE_GT"
            | "VALUE_GTEQ"
            | "VALUE_LT"
            | "VALUE_LTEQ"
            | "VALUE_TYPE"
            | "WIDTH"
            | "WITH_UNITS"
            | "X"
            | "X_AXIS_TITLE"
            | "X_ITEM"
            | "X_VALUE_TYPE"
            | "Y"
            | "Y_AXIS"
            | "Y_AXIS_TITLE"
            | "Y_ITEM"
            | "Y_OFFSET"
            | "Y_VALUE_TYPE"
            | "Z"
            | "ZOOM"
    )
}

fn parse_tool(
    name: &str,
    target: Option<String>,
    path: &Path,
    document: ConfigDocument,
) -> (ToolConfig, Vec<Diagnostic>) {
    let mut diagnostics = Vec::new();
    let mut in_multitool = false;
    let mut previous_was_tool = false;
    for statement in &document.statements {
        if !is_known_tool_keyword(&statement.keyword)
            || (name == "table_manager" && statement.keyword == "ITEM")
        {
            diagnostics.push(error(
                format!("unknown tool keyword '{}'", statement.keyword),
                statement.location.clone(),
            ));
        } else if let Some(message) =
            contextual_tool_error(name, statement, in_multitool, previous_was_tool)
        {
            diagnostics.push(error(message, statement.location.clone()));
        } else if let Some((minimum, maximum)) = tool_keyword_arity(name, &statement.keyword) {
            if !arity(statement, minimum, maximum) {
                diagnostics.push(error(
                    format!("invalid parameters for '{}'", statement.keyword),
                    statement.location.clone(),
                ));
            }
        }
        match statement.keyword.as_str() {
            "MULTITOOL_START" if name == "launcher" => in_multitool = true,
            "MULTITOOL_END" if name == "launcher" => in_multitool = false,
            _ => {}
        }
        previous_was_tool = name == "launcher" && statement.keyword == "TOOL";
        let invalid_integer = match statement.keyword.as_str() {
            "NUM_COLUMNS" => statement.arguments.first(),
            "TOOL_FONT" | "LABEL_FONT" => statement.arguments.get(1),
            _ => None,
        };
        if invalid_integer.is_some_and(|value| !is_ruby_integer(value)) {
            diagnostics.push(error(
                format!("'{}' requires an integer argument", statement.keyword),
                statement.location.clone(),
            ));
        }
    }
    diagnostics.extend(document.diagnostics);

    (
        ToolConfig {
            name: name.to_string(),
            target,
            path: path.to_path_buf(),
            statements: document.statements,
            generic_blocks: document.generic_blocks,
        },
        diagnostics,
    )
}

fn contextual_tool_error(
    tool: &str,
    statement: &ConfigStatement,
    in_multitool: bool,
    previous_was_tool: bool,
) -> Option<String> {
    let count = statement.arguments.len();
    match (tool, statement.keyword.as_str()) {
        ("launcher", "TOOL") => {
            let valid = if in_multitool {
                count == 1
            } else {
                count >= 2 && (count <= 3 || count % 2 == 1)
            };
            (!valid).then(|| "invalid parameters for 'TOOL'".to_string())
        }
        ("launcher", "DONT_CAPTURE_IO") if !previous_was_tool => {
            Some("DONT_CAPTURE_IO must follow a TOOL".to_string())
        }
        ("tlm_extractor", "ITEM") => match statement.arguments.get(3).map(String::as_str) {
            Some(value)
                if !matches!(
                    value.to_ascii_uppercase().as_str(),
                    "RAW" | "CONVERTED" | "FORMATTED" | "WITH_UNITS"
                ) =>
            {
                Some(format!("unsupported ITEM value type '{value}'"))
            }
            _ if !(3..=6).contains(&count) => Some("invalid parameters for 'ITEM'".to_string()),
            _ => None,
        },
        ("table_manager", "TABLE") => {
            let endianness_first = statement.arguments.get(1).is_some_and(|value| {
                value.eq_ignore_ascii_case("BIG_ENDIAN")
                    || value.eq_ignore_ascii_case("LITTLE_ENDIAN")
            });
            let legacy_endianness = statement.arguments.get(3).is_some_and(|value| {
                value.eq_ignore_ascii_case("BIG_ENDIAN")
                    || value.eq_ignore_ascii_case("LITTLE_ENDIAN")
            });
            let valid = match (
                endianness_first,
                legacy_endianness,
                statement.arguments.get(2).map(String::as_str),
            ) {
                (true, _, Some(value)) if value.eq_ignore_ascii_case("ONE_DIMENSIONAL") => {
                    (3..=4).contains(&count)
                }
                (true, _, Some(value)) if value.eq_ignore_ascii_case("TWO_DIMENSIONAL") => {
                    (4..=5).contains(&count)
                }
                (false, true, Some(value))
                    if value.eq_ignore_ascii_case("ONE_DIMENSIONAL")
                        || value.eq_ignore_ascii_case("TWO_DIMENSIONAL") =>
                {
                    (4..=5).contains(&count)
                }
                _ => false,
            };
            (!valid).then(|| "invalid parameters for 'TABLE'".to_string())
        }
        _ => None,
    }
}

fn tool_keyword_arity(tool: &str, keyword: &str) -> Option<(usize, Option<usize>)> {
    let contextual = match (tool, keyword) {
        ("launcher", "LABEL") => Some((1, Some(1))),
        _ => None,
    };
    if contextual.is_some() {
        return contextual;
    }
    let rule = match keyword {
        "AUTO_INTERFACE_TARGETS"
        | "DISABLE_DISCONNECT"
        | "DONT_CONNECT"
        | "DONT_RECONNECT"
        | "DONT_LOG"
        | "LOG_RAW"
        | "COLLECT_METADATA"
        | "AUTO_TARGETS"
        | "NEW_COLUMN"
        | "AUTO_TARGET_COMPONENTS"
        | "AUTO_START"
        | "ALLOW_DEBUG"
        | "AUTO_CYCLE_LOGS"
        | "CREATE_DATA_PACKAGE"
        | "DONT_CAPTURE_IO"
        | "CONVERTED"
        | "DIVIDER"
        | "END"
        | "FORMATTED"
        | "GENERIC_READ_CONVERSION_END"
        | "GENERIC_WRITE_CONVERSION_END"
        | "HIDDEN"
        | "DISABLE_TEST_SUITE_START"
        | "DISABLE_TEST_GROUP_START"
        | "NO_PDF"
        | "SHOW_ON_STARTUP"
        | "MULTITOOL_END"
        | "PDF_TOC"
        | "RAW"
        | "UNEDITABLE"
        | "WITH_UNITS"
        | "STOPPED" => (0, Some(0)),
        "AUTO_TARGET" | "ROUTE" | "LOG" | "RECONNECT_DELAY" | "DELAY" => (1, Some(1)),
        "ANALYSIS"
        | "ANALYSIS_SAMPLES"
        | "CTS_TIMEOUT"
        | "DATA_OBJECT"
        | "DART_REDUCED_TYPE"
        | "DART_REDUCTION"
        | "DELIMITER"
        | "DOWNSAMPLE_SECONDS"
        | "FORMATTED_TIME_ITEM"
        | "ITEM_ARRAY_INDEX"
        | "LOG_STORED"
        | "MANUAL_X_GRID_LINE_SCALE"
        | "MANUAL_Y_GRID_LINE_SCALE"
        | "PLOT"
        | "POINTS_PLOTTED"
        | "POINTS_SAVED"
        | "POINT_SIZE"
        | "REFRESH_RATE_HZ"
        | "SECONDS_PLOTTED"
        | "SELECT_TABLE"
        | "SHOW_ABS_X_GRID_LABELS"
        | "SHOW_LEGEND"
        | "SHOW_LIMITS_LINES"
        | "SHOW_LINES"
        | "SHOW_X_GRID_LINES"
        | "SHOW_Y_GRID_LINES"
        | "TEXTURE_MAPPED_SPHERE"
        | "TIME_ITEM"
        | "TIP_TEXT"
        | "UNIQUE_IGNORE"
        | "VALUE_TYPE"
        | "X_AXIS_TITLE"
        | "X_ITEM"
        | "X_VALUE_TYPE"
        | "Y_AXIS"
        | "Y_ITEM"
        | "Y_OFFSET"
        | "Y_VALUE_TYPE"
        | "ZOOM" => (1, Some(1)),
        "AVG" | "MAX" | "MIN" | "STDDEV" | "TEXT" => (2, Some(2)),
        "LINE_DELAY"
        | "NUM_COLUMNS"
        | "PAGE"
        | "PDF_BOTTOM_MARGIN"
        | "PDF_SIDE_MARGIN"
        | "PDF_TOP_MARGIN"
        | "TARGET_PAGES"
        | "UNIX_EPOCH_X_VALUES" => (1, Some(1)),
        "CONTINUE_TEST_CASE_AFTER_ERROR"
        | "ABORT_TESTING_AFTER_ERROR"
        | "BREAK_LOOP_AFTER_ERROR"
        | "MANUAL"
        | "PAUSE_ON_ERROR"
        | "LOOP_TESTING" => (0, Some(1)),
        "DONT_OUTPUT_FILENAMES"
        | "FILL_DOWN"
        | "FULL_COLUMN_NAMES"
        | "MATLAB_HEADER"
        | "MONITOR_LIMITS"
        | "PAUSE_ON_RED"
        | "SHARE_COLUMNS"
        | "UNIQUE_ONLY" => (0, Some(0)),
        "BOUNDS" => (6, Some(6)),
        "LABEL_FONT" | "TOOL_FONT" => (2, Some(2)),
        "PDF_COVER" | "PDF_FOOTER" | "PDF_HEADER" => (2, Some(2)),
        "CENTER" | "POSITION" => (3, Some(3)),
        "ORIENTATION" => (4, Some(4)),
        "ROTATION_X" | "ROTATION_Y" | "ROTATION_Z" => (1, Some(1)),
        "STL_FILE" | "SHARE_COLUMN" => (1, Some(2)),
        "GLOBAL_SUBSETTING" => (3, None),
        "HORIZONTAL_LINE" => (2, Some(2)),
        "MANUAL_X_AXIS_SCALE" => (2, Some(2)),
        "MANUAL_Y_AXIS_SCALE" => (2, Some(3)),
        "RESULTS_WRITER" | "ROUTER_LOG_RAW" => (0, None),
        "EXPORTER" => (1, None),
        "ROUTER" => (2, None),
        "REQUIRE_UTILITY" | "IGNORE_TEST" | "IGNORE_TEST_SUITE" => (1, Some(1)),
        "SECTION" => (2, Some(3)),
        "TAB" => (0, Some(1)),
        "AUTO_GEM_TOOLS" => (0, Some(2)),
        "Y_AXIS_TITLE" => (1, Some(2)),
        "COLOR" => (1, Some(4)),
        "TARGET" | "SCREEN" | "GROUP" | "LOAD_UTILITY" | "OPERATOR_NAME" | "PACKET_LOG_WRITER"
        | "TABLEFILE" | "SETTING" | "GLOBAL_SETTING" | "SUBSETTING" | "TITLE" => (1, None),
        "INTERFACE_TARGET" => (2, Some(2)),
        "INTERFACE" => (2, None),
        "GROUP_SCREEN" => (2, Some(2)),
        "ADD_SHOW_ON_STARTUP" => (2, Some(4)),
        "TARGET_COMPONENT" => (1, Some(3)),
        "COMPONENT" => (2, None),
        "OPTION" => (2, None),
        "BACKGROUND_TASK" => (1, None),
        "MULTITOOL_START" => (1, Some(2)),
        "CMD_SECTION" | "TLM_SECTION" => (2, Some(3)),
        _ => return None,
    };
    Some(rule)
}

fn discover_config_root(root: &Path) -> Option<PathBuf> {
    if root.join("system").join("system.txt").is_file() {
        Some(root.to_path_buf())
    } else if root
        .join("config")
        .join("system")
        .join("system.txt")
        .is_file()
    {
        Some(root.join("config"))
    } else {
        None
    }
}

fn collect_tool_files(directory: &Path, files: &mut Vec<PathBuf>) -> std::io::Result<()> {
    if !directory.is_dir() {
        return Ok(());
    }
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_tool_files(&path, files)?;
        } else if path.extension().and_then(|extension| extension.to_str()) == Some("txt")
            && path.file_name().and_then(|name| name.to_str()) != Some("README.txt")
            && !path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with('_'))
        {
            files.push(path);
        }
    }
    Ok(())
}

fn load_target(
    config_root: &Path,
    original_name: &str,
    name: &str,
    filename: Option<&str>,
    location: &SourceLocation,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<TargetConfig> {
    let directory = config_root.join("targets").join(original_name);
    let relative_name = filename
        .unwrap_or("target.txt")
        .trim_start_matches(&['/', '\\'][..]);
    let relative_path = Path::new(relative_name);
    if relative_path
        .components()
        .any(|component| matches!(component, std::path::Component::Prefix(_)))
    {
        diagnostics.push(error("unsupported target filename", location.clone()));
        return None;
    }
    let target_path = directory.join(relative_path);
    if !directory.is_dir() {
        diagnostics.push(error(
            format!("target '{original_name}' has no target.txt"),
            SourceLocation {
                path: target_path,
                line: 1,
                column: 1,
            },
        ));
        return None;
    }
    match fs::metadata(&target_path) {
        Ok(metadata) if metadata.is_file() => {
            let document = read_document(&target_path, diagnostics);
            let (target, mut target_diagnostics) =
                parse_target(name, original_name, &directory, &target_path, document);
            diagnostics.append(&mut target_diagnostics);
            Some(target)
        }
        Err(exception)
            if exception.kind() == std::io::ErrorKind::NotFound && filename.is_none() =>
        {
            Some(target_without_file(
                name,
                original_name,
                directory,
                location.clone(),
                TargetOrigin::Configured,
            ))
        }
        Err(exception) if exception.kind() == std::io::ErrorKind::NotFound => {
            diagnostics.push(error(
                format!(
                    "target file '{}' for target '{name}' does not exist",
                    filename.unwrap()
                ),
                location.clone(),
            ));
            None
        }
        Ok(_) => {
            diagnostics.push(error(
                format!(
                    "target configuration '{}' is not a file",
                    target_path.display()
                ),
                location.clone(),
            ));
            None
        }
        Err(exception) => {
            diagnostics.push(error(
                format!(
                    "cannot inspect target configuration '{}': {exception}",
                    target_path.display()
                ),
                location.clone(),
            ));
            None
        }
    }
}

pub fn load_project(root: impl AsRef<Path>) -> ProjectLoad {
    let root = root.as_ref();
    let mut diagnostics = Vec::new();
    let Some(config_root) = discover_config_root(root) else {
        diagnostics.push(error(
            "project has no system/system.txt or config/system/system.txt",
            SourceLocation {
                path: root.join("system").join("system.txt"),
                line: 1,
                column: 1,
            },
        ));
        return ProjectLoad {
            project: None,
            diagnostics,
        };
    };

    let system_path = config_root.join("system").join("system.txt");
    let system_document = read_document(&system_path, &mut diagnostics);
    let (system, mut system_diagnostics) = parse_system(&system_path, system_document);
    diagnostics.append(&mut system_diagnostics);

    let mut targets = HashMap::new();
    let mut discovered_names = Vec::new();
    if let Some(declaration) = system
        .statements
        .iter()
        .find(|statement| statement.keyword == "AUTO_DECLARE_TARGETS")
    {
        match fs::read_dir(config_root.join("targets")) {
            Ok(entries) => {
                for entry in entries {
                    match entry {
                        Ok(entry) if entry.path().is_dir() => {
                            if let Some(name) = entry.file_name().to_str() {
                                if name != "SYSTEM" {
                                    discovered_names.push(name.to_string());
                                }
                            }
                        }
                        Ok(_) => {}
                        Err(exception) => diagnostics.push(error(
                            format!("cannot discover target: {exception}"),
                            declaration.location.clone(),
                        )),
                    }
                }
            }
            Err(exception) => diagnostics.push(error(
                format!("cannot discover targets: {exception}"),
                declaration.location.clone(),
            )),
        }
    }
    discovered_names.sort();
    discovered_names.dedup();
    let mut target_order = Vec::new();
    for statement in &system.statements {
        match statement.keyword.as_str() {
            "DECLARE_TARGET" => {
                if let Some(declaration) = system
                    .targets
                    .iter()
                    .find(|target| target.location == statement.location)
                {
                    let name = declaration
                        .substitute_name
                        .as_deref()
                        .unwrap_or(&declaration.name);
                    if let Some(target) = load_target(
                        &config_root,
                        &declaration.name,
                        name,
                        declaration.filename.as_deref(),
                        &declaration.location,
                        &mut diagnostics,
                    ) {
                        if !targets.contains_key(name) {
                            target_order.push(name.to_string());
                        }
                        targets.insert(name.to_string(), target);
                    }
                }
            }
            "AUTO_DECLARE_TARGETS" => {
                for name in &discovered_names {
                    if !targets
                        .values()
                        .any(|target: &TargetConfig| target.original_name == *name)
                    {
                        if let Some(target) = load_target(
                            &config_root,
                            name,
                            name,
                            None,
                            &statement.location,
                            &mut diagnostics,
                        ) {
                            if !targets.contains_key(name) {
                                target_order.push(name.clone());
                            }
                            targets.insert(name.clone(), target);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if !targets.contains_key("SYSTEM") {
        let directory = config_root.join("targets").join("SYSTEM");
        let target_path = directory.join("target.txt");
        let location = SourceLocation {
            path: system_path,
            line: 1,
            column: 1,
        };
        let mut target = if target_path.exists() {
            let document = read_document(&target_path, &mut diagnostics);
            let (target, mut target_diagnostics) =
                parse_target("SYSTEM", "SYSTEM", &directory, &target_path, document);
            diagnostics.append(&mut target_diagnostics);
            target
        } else {
            target_without_file(
                "SYSTEM",
                "SYSTEM",
                directory,
                location.clone(),
                TargetOrigin::Configured,
            )
        };
        target.origin = TargetOrigin::Implicit { location };
        target_order.push(target.name.clone());
        targets.insert(target.name.clone(), target);
    }

    let mut tool_files = Vec::new();
    if let Err(exception) = collect_tool_files(&config_root.join("tools"), &mut tool_files) {
        diagnostics.push(error(
            format!("cannot discover tool configuration: {exception}"),
            SourceLocation {
                path: config_root.join("tools"),
                line: 1,
                column: 1,
            },
        ));
    }
    let mut scoped_tool_files: Vec<(Option<String>, PathBuf)> =
        tool_files.into_iter().map(|path| (None, path)).collect();
    for (target_name, target) in &targets {
        let tool_directory = target.directory.join("tools");
        let mut target_tool_files = Vec::new();
        match collect_tool_files(&tool_directory, &mut target_tool_files) {
            Ok(()) => scoped_tool_files.extend(
                target_tool_files
                    .into_iter()
                    .map(|path| (Some(target_name.clone()), path)),
            ),
            Err(exception) => diagnostics.push(error(
                format!("cannot discover tools for target '{target_name}': {exception}"),
                SourceLocation {
                    path: tool_directory,
                    line: 1,
                    column: 1,
                },
            )),
        }
    }
    scoped_tool_files.sort();

    let mut tools = Vec::new();
    for (target, path) in scoped_tool_files {
        let name = path
            .parent()
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
            .unwrap_or("unknown")
            .to_string();
        let document = read_tool_document(&path);
        let (tool, mut tool_diagnostics) = parse_tool(&name, target, &path, document);
        diagnostics.append(&mut tool_diagnostics);
        tools.push(tool);
    }

    ProjectLoad {
        project: Some(ProjectConfig {
            root: config_root,
            system,
            targets,
            target_order,
            tools,
        }),
        diagnostics,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_quoted_arguments_and_comments() {
        let document = parse_document(
            "system.txt",
            "TITLE \"A title # value\" # comment\nPORT CTS_API 7777\n",
        );
        assert!(document.diagnostics.is_empty());
        assert_eq!(document.statements[0].arguments, ["A title # value"]);
        assert_eq!(document.statements[0].quoted_arguments, [true]);
        assert_eq!(document.statements[1].quoted_arguments, [false, false]);
        assert_eq!(document.statements[0].location.line, 1);
        assert_eq!(document.statements[1].location.column, 1);
    }

    #[test]
    fn validates_launcher_multitool_state() {
        let document = parse_document(
            "launcher.txt",
            "MULTITOOL_START Group\n  TOOL command\n  DONT_CAPTURE_IO\nMULTITOOL_END\n",
        );
        let (_, diagnostics) = parse_tool("launcher", None, Path::new("launcher.txt"), document);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
    }

    #[test]
    fn validates_ruby_integer_syntax_without_range_limits() {
        for value in ["0", "+12", "-12", "0x1f90", "0b10", "0o10", "010", "1_000"] {
            assert!(is_ruby_integer(value), "{value}");
        }
        for value in ["", "+", "08", "0x", "0x_1", "1__0", "1_", "nope"] {
            assert!(!is_ruby_integer(value), "{value}");
        }
        assert!(is_ruby_integer("999999999999999999999999999999999999"));
    }

    #[test]
    fn reports_unterminated_quote() {
        let document = parse_document("system.txt", "TITLE \"unfinished\nPORT CTS_API 7777\n");
        assert_eq!(document.diagnostics.len(), 1);
        assert_eq!(document.diagnostics[0].location.line, 1);
        assert_eq!(document.statements.len(), 1);
        assert_eq!(document.statements[0].keyword, "PORT");
    }

    #[test]
    fn command_and_telemetry_erb_is_not_silently_substituted() {
        for line in [
            " \u{2003}COMMAND INST <%= unsupported %>",
            " \u{2003}TELEMETRY INST <% if true %>",
        ] {
            let document = parse_document("system.txt", line);
            assert!(document.statements.is_empty());
            assert_eq!(document.diagnostics.len(), 1);
            let diagnostic = &document.diagnostics[0];
            assert!(diagnostic.message.contains("unsupported ERB"));
            assert_eq!(diagnostic.location.path, Path::new("system.txt"));
            assert_eq!(diagnostic.location.line, 1);
            assert_eq!(
                diagnostic.location.column,
                line[..line.find("<%").unwrap()].chars().count() + 1
            );
        }
    }

    #[test]
    fn configuration_validation_diagnostics_identify_declarations() {
        let (_, system) = parse_system(
            Path::new("system.txt"),
            parse_document("system.txt", " \u{2003}UNKNOWN value\n  PORT API nope\n"),
        );
        let (_, target) = parse_target(
            "INST",
            "INST",
            Path::new("."),
            Path::new("target.txt"),
            parse_document("target.txt", "  COMMANDS\n"),
        );
        let (_, tool) = parse_tool(
            "server",
            None,
            Path::new("tool.txt"),
            parse_document("tool.txt", "    INTERFACE_TARGET INST\n"),
        );
        for (diagnostics, message, path, line, column) in [
            (&system, "unknown system keyword", "system.txt", 1, 3),
            (&system, "not a valid port", "system.txt", 2, 3),
            (&target, "invalid parameters", "target.txt", 1, 3),
            (&tool, "invalid parameters", "tool.txt", 1, 5),
        ] {
            let diagnostic = diagnostics
                .iter()
                .find(|diagnostic| diagnostic.message.contains(message))
                .expect(message);
            assert_eq!(diagnostic.location.path, Path::new(path));
            assert_eq!(
                (diagnostic.location.line, diagnostic.location.column),
                (line, column)
            );
        }
    }

    #[test]
    fn ruby_like_lines_outside_conversion_blocks_are_not_silently_ignored() {
        let source = " \u{2003}if true\n  else\n  end\n  value\n  packet.get_item(\"X\")\n";
        let (_, diagnostics) = parse_system(
            Path::new("system.txt"),
            parse_document("system.txt", source),
        );
        assert_eq!(diagnostics.len(), 5, "{diagnostics:?}");
        for (index, diagnostic) in diagnostics.iter().enumerate() {
            assert!(diagnostic.message.contains("unknown system keyword"));
            assert_eq!(diagnostic.location.path, Path::new("system.txt"));
            assert_eq!(
                (diagnostic.location.line, diagnostic.location.column),
                (index + 1, 3)
            );
        }
    }

    #[test]
    fn invalid_tool_partial_names_point_to_the_render() {
        use std::time::SystemTime;

        let nonce = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "starweaves-invalid-tool-partial-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir(&root).expect("create isolated directory");
        let path = root.join("tool.txt");
        let child = root.join("child.txt");
        let valid = root.join("_valid.txt");
        fs::write(
            &path,
            " \u{2003}<%= render \"child.txt\" %>\n  <%= render \"_valid.txt\" %>\n",
        )
        .unwrap();
        fs::write(&child, "TITLE \"must not be included\"\n").unwrap();
        fs::write(
            &valid,
            "TITLE \"included\"\n \u{2003}<%= render \"child.txt\" %>\n",
        )
        .unwrap();
        let document = read_tool_document(&path);
        fs::remove_dir_all(&root).expect("remove isolated directory");

        assert_eq!(document.diagnostics.len(), 2);
        for (expected_path, line) in [(&path, 1), (&valid, 2)] {
            let diagnostic = document
                .diagnostics
                .iter()
                .find(|diagnostic| diagnostic.location.path == *expected_path)
                .expect("invalid partial diagnostic");
            assert!(diagnostic.message.contains("must begin with an underscore"));
            assert_eq!(
                (diagnostic.location.line, diagnostic.location.column),
                (line, 3)
            );
        }
        assert_eq!(document.statements.len(), 1);
        assert_eq!(document.statements[0].arguments, ["included"]);
        assert_eq!(document.statements[0].location.path, valid);
    }

    #[test]
    fn recursive_tool_partial_diagnostic_points_to_render() {
        use std::{io::Write, time::SystemTime};

        let nonce = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "_starweaves-partial-{}-{nonce}.txt",
            std::process::id()
        ));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .expect("create temporary partial");
        writeln!(
            file,
            " \u{2003}<%= render \"{}\" %>",
            path.file_name().unwrap().to_str().unwrap()
        )
        .expect("write temporary partial");
        drop(file);
        let document = read_tool_document(&path);
        let parent_name = path
            .parent()
            .unwrap()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap();
        fs::write(
            &path,
            format!(
                "  <%= render \"../{parent_name}/{}\" %>\n",
                path.file_name().unwrap().to_str().unwrap()
            ),
        )
        .expect("write alternate recursive path");
        let alternate = read_tool_document(&path);
        fs::remove_file(&path).expect("remove temporary partial");

        assert_eq!(document.diagnostics.len(), 1);
        assert!(document.diagnostics[0]
            .message
            .contains("recursive tool partial"));
        assert_eq!(document.diagnostics[0].location.path, path);
        assert_eq!(
            (
                document.diagnostics[0].location.line,
                document.diagnostics[0].location.column
            ),
            (1, 3)
        );
        assert_eq!(alternate.diagnostics.len(), 1);
        assert!(alternate.diagnostics[0]
            .message
            .contains("recursive tool partial"));
        assert_eq!(alternate.diagnostics[0].location.path, path);
    }

    #[test]
    fn reports_unsupported_erb_without_rejecting_comments() {
        let document = parse_document(
            "tool.txt",
            "#<% ignored comment %>\nITEM <%= dynamic_value %>\n",
        );
        assert_eq!(document.diagnostics.len(), 1);
        assert!(document.diagnostics[0]
            .message
            .contains("unsupported ERB expression"));
        assert_eq!(document.diagnostics[0].location.line, 2);
    }

    #[test]
    fn malformed_and_unsupported_erb_points_to_the_tag() {
        let cases = [
            (" \u{2003}ITEM X <% if true %>", "unsupported ERB control"),
            (" \u{2003}ITEM X <%= value %>", "unsupported ERB expression"),
            (
                " \u{2003}COMMAND X <% if true %>",
                "unsupported ERB control",
            ),
            (
                " \u{2003}TELEMETRY X <%= unfinished",
                "unterminated ERB expression",
            ),
        ];
        for (line, message) in cases {
            let document = parse_document("invalid.txt", line);
            assert_eq!(
                document.diagnostics.len(),
                1,
                "{line}: {:?}",
                document.diagnostics
            );
            let diagnostic = &document.diagnostics[0];
            assert!(diagnostic.message.contains(message), "{diagnostic:?}");
            assert_eq!(diagnostic.location.path, Path::new("invalid.txt"));
            assert_eq!(diagnostic.location.line, 1);
            assert_eq!(
                diagnostic.location.column,
                line[..line.find("<%").unwrap()].chars().count() + 1
            );
        }
    }

    #[test]
    fn preserves_generic_conversion_source_with_locations() {
        let document = parse_document(
            "table.txt",
            "GENERIC_WRITE_CONVERSION_START\n  value = packet.read('X')\nGENERIC_WRITE_CONVERSION_END\n",
        );
        assert!(document.diagnostics.is_empty());
        assert_eq!(document.generic_blocks.len(), 1);
        assert_eq!(document.generic_blocks[0].kind, "GENERIC_WRITE_CONVERSION");
        assert_eq!(
            document.generic_blocks[0].body,
            "  value = packet.read('X')\n"
        );
        assert_eq!(document.generic_blocks[0].location.line, 1);
        assert_eq!(
            document.generic_blocks[0]
                .end_location
                .as_ref()
                .map(|location| location.line),
            Some(3)
        );
    }

    #[test]
    fn reports_invalid_tool_arity_at_the_keyword_location() {
        let document = parse_document("server.txt", "INTERFACE_TARGET INST\n");
        let (_, diagnostics) =
            parse_tool("cmd_tlm_server", None, Path::new("server.txt"), document);
        assert_eq!(diagnostics.len(), 1);
        assert!(diagnostics[0]
            .message
            .contains("invalid parameters for 'INTERFACE_TARGET'"));
        assert_eq!(diagnostics[0].location.line, 1);
    }

    #[test]
    fn reports_unterminated_generic_conversion_block() {
        let document = parse_document(
            "table.txt",
            "GENERIC_READ_CONVERSION_START\nvalue = packet.read('X')\n",
        );
        assert_eq!(document.diagnostics.len(), 1);
        assert!(document.diagnostics[0]
            .message
            .contains("unterminated GENERIC_READ_CONVERSION"));
        assert_eq!(document.diagnostics[0].location.line, 1);
    }

    #[test]
    fn rejects_unknown_system_keyword() {
        let mut document = parse_document("system.txt", "BOGUS value\n");
        let mut diagnostics = Vec::new();
        validate_system(&mut document, &mut diagnostics);
        assert!(diagnostics
            .iter()
            .any(|diagnostic| diagnostic.message.contains("unknown system keyword")));
    }

    #[test]
    fn malformed_declaration_does_not_panic() {
        let document = parse_document("system.txt", "DECLARE_TARGET\n");
        let (_, diagnostics) = parse_system(Path::new("system.txt"), document);
        assert!(diagnostics
            .iter()
            .any(|diagnostic| diagnostic.message.contains("invalid parameters")));
    }

    #[test]
    fn loads_demo_and_install_fixtures() {
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/fixtures/cosmos-4.5.2");
        let golden_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/golden/configuration_diagnostics.jsonl");
        let golden = fs::read_to_string(golden_path).expect("configuration golden should load");

        for project in ["demo", "install"] {
            let loaded = load_project(fixture.join(project));
            assert!(
                loaded.diagnostics.is_empty(),
                "{project}: {:?}",
                loaded.diagnostics
            );
            let project_config = loaded.project.expect("project config should load");
            let mut actual_targets: Vec<_> = project_config.targets.keys().cloned().collect();
            actual_targets.sort();
            assert_eq!(
                actual_targets,
                golden_project_targets(&golden, project),
                "{project}: target set differs from Ruby baseline"
            );
            assert!(project_config
                .system
                .statements
                .iter()
                .all(|statement| statement.location.line > 0 && statement.location.path.is_file()));
            assert!(project_config.targets.values().all(|target| {
                target.path.as_ref().is_some_and(|path| path.is_file())
                    && target.statements.iter().all(|statement| {
                        statement.location.line > 0 && statement.location.path.is_file()
                    })
            }));
            assert!(project_config.tools.iter().all(|tool| {
                tool.path.is_file()
                    && tool.statements.iter().all(|statement| {
                        statement.location.line > 0 && statement.location.path.is_file()
                    })
            }));
            if project == "demo" {
                let target_scoped_tool = project_config
                    .tools
                    .iter()
                    .find(|tool| {
                        tool.target.as_deref() == Some("INST")
                            && tool.path.ends_with("McConfigTable_def.txt")
                    })
                    .expect("target-local table manager configuration should load");
                assert_eq!(target_scoped_tool.generic_blocks.len(), 1);
                assert!(target_scoped_tool.generic_blocks[0]
                    .body
                    .contains("packet.get_item"));
                let mut target_names: Vec<_> = project_config.targets.keys().cloned().collect();
                target_names.sort();
                assert_eq!(
                    target_names,
                    ["DART", "EXAMPLE", "INST", "INST2", "SYSTEM", "TEMPLATED"]
                );
                assert!(project_config.targets.contains_key("INST"));
                assert!(project_config.targets.contains_key("INST2"));
                assert_eq!(
                    project_config.targets["INST"].path,
                    project_config.targets["INST2"].path
                );
                let extractor = project_config
                    .tools
                    .iter()
                    .find(|tool| tool.target.is_none() && tool.path.ends_with("tlm_extractor.txt"))
                    .expect("telemetry extractor configuration should load");
                let included_item = extractor
                    .statements
                    .iter()
                    .find(|statement| {
                        statement.keyword == "ITEM"
                            && statement.arguments == ["INST", "ADCS", "TIMESECONDS"]
                    })
                    .expect("rendered time item should be included");
                assert!(included_item.location.path.ends_with("_adcs_time.txt"));
                assert_eq!(included_item.location.line, 1);
                assert!(!project_config
                    .tools
                    .iter()
                    .any(|tool| tool.path.ends_with("_adcs_time.txt")));
            } else {
                assert_eq!(
                    project_config
                        .targets
                        .keys()
                        .map(String::as_str)
                        .collect::<Vec<_>>(),
                    ["SYSTEM"]
                );
            }
        }
    }

    fn golden_project_targets(golden: &str, fixture: &str) -> Vec<String> {
        let fixture_marker = format!("\"fixture\":\"{fixture}\",\"case\":\"project_load\"");
        let record = golden
            .lines()
            .find(|line| line.contains(&fixture_marker))
            .unwrap_or_else(|| panic!("missing project_load golden for {fixture}"));
        let targets_marker = "\"targets\":[";
        let targets_start = record
            .find(targets_marker)
            .unwrap_or_else(|| panic!("missing target list in {fixture} golden"))
            + targets_marker.len();
        let targets_end = targets_start
            + record[targets_start..]
                .find(']')
                .unwrap_or_else(|| panic!("unterminated target list in {fixture} golden"));

        record[targets_start..targets_end]
            .split(',')
            .filter(|target| !target.is_empty())
            .map(|target| target.trim_matches('"').to_string())
            .collect()
    }
}

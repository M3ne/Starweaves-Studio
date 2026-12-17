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
    pub location: SourceLocation,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConfigDocument {
    pub statements: Vec<ConfigStatement>,
    pub diagnostics: Vec<Diagnostic>,
}

pub fn parse_document(path: impl AsRef<Path>, source: &str) -> ConfigDocument {
    let path = path.as_ref();
    let mut document = ConfigDocument::default();

    for (line_index, source_line) in source.lines().enumerate() {
        let line_number = line_index + 1;
        let mut line = source_line.to_string();
        let first_word = line.split_whitespace().next();
        if line.contains("<%") && !matches!(first_word, Some("COMMAND" | "TELEMETRY")) {
            continue;
        }
        if line.contains("<%") {
            let mut cleaned = String::new();
            let mut remaining = line.as_str();
            while let Some(start) = remaining.find("<%") {
                cleaned.push_str(&remaining[..start]);
                if let Some(end) = remaining[start + 2..].find("%>") {
                    cleaned.push_str("template");
                    remaining = &remaining[start + 2 + end + 2..];
                } else {
                    cleaned.push_str(&remaining[start..]);
                    remaining = "";
                    break;
                }
            }
            cleaned.push_str(remaining);
            line = cleaned;
        }

        let trimmed = line.trim_start();
        if trimmed.is_empty()
            || trimmed.starts_with('#')
            || matches!(
                trimmed.split_whitespace().next(),
                Some("if" | "else" | "elsif" | "end" | "unless" | "when" | "case" | "for")
            )
            || trimmed.starts_with("packet.get_item")
            || trimmed == "value"
            || trimmed.starts_with("value ")
        {
            continue;
        }

        let mut tokens = Vec::new();
        let mut index = line.len() - trimmed.len();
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
                    break;
                }
                tokens.push(value);
            } else {
                while index < chars.len() && !chars[index].is_whitespace() && chars[index] != '#' {
                    index += 1;
                }
                tokens.push(chars[start..index].iter().collect());
            }
        }

        if let Some(keyword) = tokens.first() {
            document.statements.push(ConfigStatement {
                keyword: keyword.clone(),
                arguments: tokens[1..].to_vec(),
                location: SourceLocation {
                    path: path.to_path_buf(),
                    line: line_number,
                    column: line.len() - trimmed.len() + 1,
                },
            });
        }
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
    pub path: PathBuf,
    pub command_files: Vec<String>,
    pub telemetry_files: Vec<String>,
    pub statements: Vec<ConfigStatement>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolConfig {
    pub name: String,
    pub path: PathBuf,
    pub statements: Vec<ConfigStatement>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectConfig {
    pub root: PathBuf,
    pub system: SystemConfig,
    pub targets: HashMap<String, TargetConfig>,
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

fn is_known_system_keyword(keyword: &str) -> bool {
    matches!(
        keyword,
        "DECLARE_TARGET"
            | "AUTO_DECLARE_TARGETS"
            | "LISTEN_HOST"
            | "CONNECT_HOST"
            | "PORT"
            | "DEFAULT_PACKET_LOG_WRITER"
            | "DEFAULT_PACKET_LOG_READER"
            | "PATH"
            | "ALLOW_ACCESS"
            | "ENABLE_SOUND"
            | "DISABLE_DNS"
            | "STALENESS_SECONDS"
            | "META_INIT"
            | "ADD_HASH_FILE"
            | "CLASSIFICATION"
            | "ALLOW_ROUTER_COMMANDING"
            | "ALLOW_HOST"
            | "ALLOW_ORIGIN"
            | "X_CSRF_TOKEN"
    )
}

fn validate_system(document: &mut ConfigDocument, diagnostics: &mut Vec<Diagnostic>) {
    for statement in &document.statements {
        let valid = match statement.keyword.as_str() {
            "DECLARE_TARGET" => arity(statement, 1, Some(2)),
            "AUTO_DECLARE_TARGETS" => arity(statement, 0, Some(0)),
            "LISTEN_HOST" | "CONNECT_HOST" => arity(statement, 2, Some(2)),
            "PORT" => arity(statement, 2, Some(2)),
            "DEFAULT_PACKET_LOG_WRITER" | "DEFAULT_PACKET_LOG_READER" => arity(statement, 1, None),
            "PATH" => arity(statement, 2, Some(2)),
            "ALLOW_ACCESS" | "META_INIT" | "ADD_HASH_FILE" | "ALLOW_HOST" | "ALLOW_ORIGIN"
            | "X_CSRF_TOKEN" => arity(statement, 1, Some(1)),
            "ENABLE_SOUND" | "DISABLE_DNS" | "ALLOW_ROUTER_COMMANDING" => {
                arity(statement, 0, Some(0))
            }
            "STALENESS_SECONDS" => arity(statement, 1, Some(1)),
            "CLASSIFICATION" => arity(statement, 2, Some(4)),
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
                if value.parse::<u16>().is_err() {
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
                substitute_name: statement.arguments.get(1).cloned(),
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
    )
}

fn parse_target(
    name: &str,
    path: &Path,
    document: ConfigDocument,
) -> (TargetConfig, Vec<Diagnostic>) {
    let mut diagnostics = Vec::new();
    let mut command_files = Vec::new();
    let mut telemetry_files = Vec::new();

    for statement in &document.statements {
        let valid = match statement.keyword.as_str() {
            "REQUIRE" | "IGNORE_PARAMETER" | "IGNORE_ITEM" => arity(statement, 1, Some(1)),
            "COMMANDS" | "TELEMETRY" => arity(statement, 1, None),
            "AUTO_SCREEN_SUBSTITUTE" | "CMD_UNIQUE_ID_MODE" => arity(statement, 0, Some(0)),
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
            path: path.to_path_buf(),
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
            | "POLY_READ_CONVERSION"
            | "POLY_WRITE_CONVERSION"
            | "GENERIC_WRITE_CONVERSION_START"
            | "GENERIC_WRITE_CONVERSION_END"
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
    )
}

fn parse_tool(name: &str, path: &Path, document: ConfigDocument) -> (ToolConfig, Vec<Diagnostic>) {
    let mut diagnostics = Vec::new();
    for statement in &document.statements {
        if !is_known_tool_keyword(&statement.keyword) {
            diagnostics.push(error(
                format!("unknown tool keyword '{}'", statement.keyword),
                statement.location.clone(),
            ));
        }
    }
    diagnostics.extend(document.diagnostics);

    (
        ToolConfig {
            name: name.to_string(),
            path: path.to_path_buf(),
            statements: document.statements,
        },
        diagnostics,
    )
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
        {
            files.push(path);
        }
    }
    Ok(())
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
    let mut target_names = Vec::new();
    if system
        .statements
        .iter()
        .any(|statement| statement.keyword == "AUTO_DECLARE_TARGETS")
    {
        if let Ok(entries) = fs::read_dir(config_root.join("targets")) {
            for entry in entries.flatten() {
                if entry.path().is_dir() {
                    if let Some(name) = entry.file_name().to_str() {
                        target_names.push(name.to_string());
                    }
                }
            }
        }
    }
    for declaration in &system.targets {
        target_names.push(declaration.name.clone());
    }

    target_names.sort();
    target_names.dedup();
    for name in target_names {
        let target_path = config_root.join("targets").join(&name).join("target.txt");
        if !target_path.is_file() {
            diagnostics.push(error(
                format!("target '{name}' has no target.txt"),
                SourceLocation {
                    path: target_path,
                    line: 1,
                    column: 1,
                },
            ));
            continue;
        }
        let document = read_document(&target_path, &mut diagnostics);
        let (target, mut target_diagnostics) = parse_target(&name, &target_path, document);
        diagnostics.append(&mut target_diagnostics);
        targets.insert(name, target);
    }

    for declaration in &system.targets {
        let Some(alias) = declaration.substitute_name.as_ref() else {
            continue;
        };
        if targets.contains_key(alias) {
            diagnostics.push(error(
                format!("target alias '{alias}' is declared more than once"),
                declaration.location.clone(),
            ));
            continue;
        }
        let Some(mut target) = targets.get(&declaration.name).cloned() else {
            continue;
        };
        target.name = alias.clone();
        targets.insert(alias.clone(), target);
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
    tool_files.sort();

    let mut tools = Vec::new();
    for path in tool_files {
        let name = path
            .parent()
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
            .unwrap_or("unknown")
            .to_string();
        let document = read_document(&path, &mut diagnostics);
        let (tool, mut tool_diagnostics) = parse_tool(&name, &path, document);
        diagnostics.append(&mut tool_diagnostics);
        tools.push(tool);
    }

    ProjectLoad {
        project: Some(ProjectConfig {
            root: config_root,
            system,
            targets,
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
        assert_eq!(document.statements[0].location.line, 1);
        assert_eq!(document.statements[1].location.column, 1);
    }

    #[test]
    fn reports_unterminated_quote() {
        let document = parse_document("system.txt", "TITLE \"unfinished\n");
        assert_eq!(document.diagnostics.len(), 1);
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
        for project in ["demo", "install"] {
            let loaded = load_project(fixture.join(project));
            assert!(
                loaded.diagnostics.is_empty(),
                "{project}: {:?}",
                loaded.diagnostics
            );
            let project_config = loaded.project.expect("project config should load");
            assert!(project_config
                .system
                .statements
                .iter()
                .all(|statement| statement.location.line > 0 && statement.location.path.is_file()));
            assert!(project_config.targets.values().all(|target| {
                target.path.is_file()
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
}

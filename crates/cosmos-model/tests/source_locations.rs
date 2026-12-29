use cosmos_config::{
    parse_document, ConfigStatement, DiagnosticSeverity, RawConfigBlock, SourceLocation,
    TargetOrigin,
};
use cosmos_model::{
    load_project_model, parse_packet_file_resolved, ConversionDefinition, ModelOrigin, PacketKind,
};
use std::{fs, path::Path, time::SystemTime};

fn source_at(location: &SourceLocation) -> String {
    let source = fs::read_to_string(&location.path)
        .unwrap_or_else(|error| panic!("{}: {error}", location.path.display()));
    assert!(location.line > 0 && location.column > 0, "{location:?}");
    let line = source
        .lines()
        .nth(location.line - 1)
        .unwrap_or_else(|| panic!("line does not exist: {location:?}"));
    let offset = location.column - 1;
    assert!(
        offset < line.chars().count(),
        "column outside source: {location:?}"
    );
    line.chars().skip(offset).collect()
}

fn assert_keyword(location: &SourceLocation, keyword: &str) {
    let source = source_at(location);
    assert!(
        source.starts_with(keyword),
        "{location:?}: expected {keyword}, found {source:?}"
    );
}

fn assert_statement(statement: &ConfigStatement) {
    assert_keyword(&statement.location, &statement.keyword);
}

fn assert_block(block: &RawConfigBlock) {
    assert_keyword(&block.location, &format!("{}_START", block.kind));
    assert_keyword(
        block.end_location.as_ref().expect("generic block end"),
        &format!("{}_END", block.kind),
    );
}

#[test]
fn loaded_fixtures_have_source_locations_for_model_objects() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/fixtures/cosmos-4.5.2");
    for fixture in ["demo", "install"] {
        let loaded = load_project_model(root.join(fixture));
        assert!(loaded.diagnostics.is_empty(), "{:?}", loaded.diagnostics);
        let project = loaded.project.unwrap();
        assert!(project.config.system.path.is_file());
        for declaration in &project.config.system.targets {
            let source = source_at(&declaration.location);
            assert!(
                source.starts_with("DECLARE_TARGET"),
                "{fixture}: {source:?}"
            );
        }
        for statement in &project.config.system.statements {
            assert_statement(statement);
        }
        for target in project.config.targets.values() {
            assert!(target.path.as_ref().is_some_and(|path| path.is_file()));
            for statement in &target.statements {
                assert_statement(statement);
            }
        }
        for tool in &project.config.tools {
            assert!(tool.path.is_file());
            for statement in &tool.statements {
                assert_statement(statement);
            }
            for block in &tool.generic_blocks {
                assert_block(block);
            }
        }
        for group in &project.limits_groups {
            assert_keyword(&group.location, "LIMITS_GROUP");
            for item in &group.items {
                assert_keyword(&item.location, "LIMITS_GROUP_ITEM");
            }
        }
        for packet in &project.packets {
            let packet_keyword = if packet.kind == PacketKind::Telemetry
                || packet.origin == ModelOrigin::SystemMetaCommand
            {
                "TELEMETRY"
            } else {
                "COMMAND"
            };
            assert_keyword(&packet.location, packet_keyword);
            for statement in &packet.source_statements {
                assert_statement(statement);
            }
            for processor in &packet.processors {
                assert_keyword(&processor.location, "PROCESSOR");
            }
            for item in &packet.items {
                if item.origin == ModelOrigin::ReservedTelemetryItem {
                    assert_eq!(item.location, packet.location);
                } else {
                    let source = source_at(&item.location);
                    assert!(
                        source.starts_with("ITEM ")
                            || source.starts_with("PARAMETER ")
                            || source.starts_with("ID_")
                            || source.starts_with("ARRAY_")
                            || source.starts_with("APPEND_"),
                        "{}: {:?}: {source:?}",
                        item.name,
                        item.location
                    );
                }
                for statement in &item.source_statements {
                    assert_statement(statement);
                }
                for state in &item.states {
                    assert_keyword(&state.location, "STATE");
                }
                for limits in &item.limits {
                    assert_keyword(&limits.location, "LIMITS");
                }
                if let Some(response) = &item.limits_response {
                    assert_keyword(&response.location, "LIMITS_RESPONSE");
                }
                if let Some(units) = &item.units {
                    assert_keyword(&units.location, "UNITS");
                }
                for (value, location, modifier) in [
                    (
                        &item.constraints.minimum,
                        &item.constraints.minimum_location,
                        "MINIMUM_VALUE",
                    ),
                    (
                        &item.constraints.maximum,
                        &item.constraints.maximum_location,
                        "MAXIMUM_VALUE",
                    ),
                    (
                        &item.constraints.default_value,
                        &item.constraints.default_value_location,
                        "DEFAULT_VALUE",
                    ),
                ] {
                    assert_eq!(value.is_some(), location.is_some());
                    if let Some(location) = location {
                        if location != &item.location {
                            assert_keyword(location, modifier);
                        } else {
                            source_at(location);
                        }
                    }
                }
                for conversion in &item.conversions {
                    let (location, keyword) = match conversion {
                        ConversionDefinition::PolynomialRead { location, .. } => {
                            (location, "POLY_READ_CONVERSION")
                        }
                        ConversionDefinition::PolynomialWrite { location, .. } => {
                            (location, "POLY_WRITE_CONVERSION")
                        }
                        ConversionDefinition::NamedRead { location, .. } => {
                            (location, "READ_CONVERSION")
                        }
                        ConversionDefinition::NamedWrite { location, .. } => {
                            (location, "WRITE_CONVERSION")
                        }
                        ConversionDefinition::SegmentedRead { location, .. } => {
                            (location, "SEG_POLY_READ_CONVERSION")
                        }
                        ConversionDefinition::SegmentedWrite { location, .. } => {
                            (location, "SEG_POLY_WRITE_CONVERSION")
                        }
                    };
                    if item.origin == ModelOrigin::ReservedTelemetryItem {
                        assert_eq!(location, &packet.location);
                    } else {
                        assert_keyword(location, keyword);
                    }
                }
                for block in &item.generic_conversions {
                    assert_block(block);
                }
            }
        }
    }
}

#[test]
fn aliases_partials_loops_and_overrides_keep_their_origins() {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/fixtures/cosmos-4.5.2/demo");
    let project = load_project_model(root).project.unwrap();
    let alias = project
        .config
        .system
        .targets
        .iter()
        .find(|target| target.substitute_name.as_deref() == Some("INST2"))
        .expect("alias declaration");
    assert_keyword(&alias.location, "DECLARE_TARGET");
    assert_eq!(
        project.targets["INST"].config.path,
        project.targets["INST2"].config.path
    );
    let packet = project
        .packets
        .iter()
        .find(|packet| packet.target == "INST" && packet.name == "SETPARAMS")
        .unwrap();
    let partial = packet
        .items
        .iter()
        .find(|item| item.name == "CCSDSVER")
        .unwrap();
    assert!(partial.location.path.ends_with("_ccsds_cmd.txt"));
    let loop_item = packet
        .items
        .iter()
        .find(|item| item.name == "VALUE5")
        .unwrap();
    assert!(loop_item.location.path.ends_with("inst_cmds.txt"));
    assert_eq!(loop_item.location.line, 29);
    let panel = project
        .packets
        .iter()
        .find(|packet| packet.target == "INST" && packet.name == "MECH")
        .unwrap()
        .items
        .iter()
        .find(|item| item.name == "SLRPNL1")
        .unwrap();
    let limits = panel.limits.last().unwrap();
    assert!(limits.location.path.ends_with("inst_tlm_override.txt"));
    assert_eq!(limits.location.line, 10);
}

#[test]
fn template_diagnostics_point_to_the_original_column() {
    for line in [
        "  APPEND_ITEM <%= @target_name %> 8 UINT \"unterminated",
        " \u{2003}APPEND_ITEM <%= @target_name %> 8 UINT \"unterminated",
    ] {
        let source = format!("TELEMETRY INST STATUS BIG_ENDIAN\n{line}\n");
        let result = parse_packet_file_resolved("template.txt", &source, "\u{e9}");
        let diagnostic = result
            .diagnostics
            .iter()
            .find(|diagnostic| diagnostic.message.contains("unterminated quoted string"))
            .expect("unterminated quote diagnostic");
        assert_eq!(diagnostic.location.path, Path::new("template.txt"));
        assert_eq!(diagnostic.location.line, 2);
        assert_eq!(
            diagnostic.location.column,
            line.chars().position(|character| character == '"').unwrap() + 1
        );
    }

    let result = parse_packet_file_resolved("template.txt", "  <% unless true %>   \n", "INST");
    assert_eq!(result.diagnostics[0].location.column, 3);
}

#[test]
fn malformed_item_is_not_created_from_partial_tokens() {
    let source = "TELEMETRY INST STATUS BIG_ENDIAN\n  APPEND_ITEM BAD 8 UINT \"unfinished\n  APPEND_ITEM GOOD 8 UINT\n";
    let result = parse_packet_file_resolved("bad-item.txt", source, "INST");
    let error = result
        .diagnostics
        .iter()
        .find(|error| error.message.contains("unterminated quoted string"))
        .unwrap();
    assert_eq!(error.location.path, Path::new("bad-item.txt"));
    assert_eq!((error.location.line, error.location.column), (2, 26));
    assert_eq!(result.packets[0].items.len(), 1);
    assert_eq!(result.packets[0].items[0].name, "GOOD");
    assert_eq!(result.packets[0].items[0].bit_offset, 0);
}

#[test]
fn blank_template_expansions_do_not_shift_later_origins() {
    let result = parse_packet_file_resolved(
        "template.txt",
        "<% (1..2).each do |i| %>\n\
         \n\
         <% end %>\n\
         TELEMETRY INST STATUS BIG_ENDIAN\n\
         APPEND_ITEM VALUE 8 UINT\n",
        "INST",
    );
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    assert_eq!(result.packets[0].location.line, 4);
    assert_eq!(result.packets[0].items[0].location.line, 5);
}

#[test]
fn multiline_template_values_are_reported_without_panicking() {
    let result = parse_packet_file_resolved(
        "template.txt",
        "  TELEMETRY <%= @target_name %> STATUS BIG_ENDIAN\n",
        "INST\nOTHER",
    );
    assert_eq!(result.diagnostics.len(), 1);
    assert!(result.diagnostics[0].message.contains("multiple lines"));
    assert_eq!(result.diagnostics[0].location.line, 1);
    assert_eq!(result.diagnostics[0].location.column, 13);
}

#[test]
fn tokenizer_diagnostic_points_to_the_quote() {
    let line = " \u{2003}ITEM NAME \"unterminated";
    let document = parse_document("invalid.txt", line);
    assert_eq!(document.diagnostics.len(), 1);
    assert_eq!(document.diagnostics[0].location.line, 1);
    assert!(document.statements.is_empty());
    assert_eq!(
        document.diagnostics[0].location.column,
        line.chars().position(|character| character == '"').unwrap() + 1
    );
}

#[test]
fn malformed_packet_diagnostics_keep_their_source_locations() {
    let cases = [
        ("  TELEMETRY INST\n", "packet declaration requires", 1, 3),
        ("  TELEMETRY INST STATUS SIDEWAYS\n", "unknown byte order", 1, 3),
        ("  APPEND_ITEM VALUE 8 UINT\n", "item declaration has no packet", 1, 3),
        (
            "TELEMETRY INST STATUS BIG_ENDIAN\n  APPEND_ITEM VALUE nope UINT\n",
            "not a valid non-negative integer",
            2,
            3,
        ),
        (
            "TELEMETRY INST STATUS BIG_ENDIAN\n  APPEND_ITEM VALUE 8 UINT\n    UNITS CELSIUS\n",
            "UNITS requires",
            3,
            5,
        ),
        (
            "TELEMETRY INST STATUS BIG_ENDIAN\n  UNKNOWN value\n",
            "unknown packet keyword",
            2,
            3,
        ),
        (
            "TELEMETRY INST STATUS BIG_ENDIAN\n  MACRO_APPEND_START 1 2\n",
            "file ended before MACRO_APPEND_END",
            2,
            3,
        ),
        (
            "TELEMETRY INST STATUS BIG_ENDIAN\n  APPEND_ITEM VALUE 8 UINT\n    GENERIC_READ_CONVERSION_START\nvalue\n",
            "unterminated GENERIC_READ_CONVERSION",
            3,
            5,
        ),
    ];
    for (source, message, line, column) in cases {
        let result = parse_packet_file_resolved("invalid-packet.txt", source, "INST");
        let diagnostic = result
            .diagnostics
            .iter()
            .find(|diagnostic| diagnostic.message.contains(message))
            .unwrap_or_else(|| panic!("{message}: {:?}", result.diagnostics));
        assert_eq!(diagnostic.location.path, Path::new("invalid-packet.txt"));
        assert_eq!(
            (diagnostic.location.line, diagnostic.location.column),
            (line, column)
        );
    }
}

#[test]
fn nested_macro_diagnostic_points_to_the_nested_declaration() {
    let result = parse_packet_file_resolved(
        "macros.txt",
        "TELEMETRY INST STATUS BIG_ENDIAN\n  MACRO_APPEND_START 1 2\n \u{2003}MACRO_APPEND_START 3 4\n",
        "INST",
    );
    let diagnostic = result
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.message.contains("cannot be nested"))
        .expect("nested macro diagnostic");
    assert_eq!(diagnostic.location.path, Path::new("macros.txt"));
    assert_eq!(
        (diagnostic.location.line, diagnostic.location.column),
        (3, 3)
    );
}

#[test]
fn malformed_item_modifiers_report_their_own_locations() {
    let result = parse_packet_file_resolved(
        "modifiers.txt",
        "TELEMETRY INST STATUS BIG_ENDIAN\n\
         APPEND_ITEM VALUE 8 UINT\n\
         \u{2003}STATE ONLY\n\
         \u{2003}LIMITS DEFAULT bad ENABLED 1 2 3 4\n\
         \u{2003}LIMITS_RESPONSE\n\
         \u{2003}READ_CONVERSION\n\
         \u{2003}POLY_READ_CONVERSION nope\n\
         \u{2003}OVERFLOW BAD\n\
         \u{2003}REQUIRED\n\
         \u{2003}SEG_POLY_WRITE_CONVERSION 1\n",
        "INST",
    );
    let cases = [
        (3, "STATE requires"),
        (4, "LIMITS has invalid"),
        (5, "LIMITS_RESPONSE requires"),
        (6, "READ_CONVERSION requires"),
        (7, "non-numeric coefficient"),
        (8, "unsupported OVERFLOW"),
        (9, "REQUIRED only applies"),
        (10, "requires at least two arguments"),
    ];
    assert_eq!(
        result.diagnostics.len(),
        cases.len(),
        "{:?}",
        result.diagnostics
    );
    for (line, message) in cases {
        let diagnostic = result
            .diagnostics
            .iter()
            .find(|diagnostic| diagnostic.message.contains(message))
            .unwrap_or_else(|| panic!("{message}: {:?}", result.diagnostics));
        assert_eq!(diagnostic.location.path, Path::new("modifiers.txt"));
        assert_eq!(
            (diagnostic.location.line, diagnostic.location.column),
            (line, 2)
        );
    }
}

#[test]
fn rejected_constraint_modifiers_do_not_steal_diagnostic_locations() {
    for (constraints, message, modifier) in [
        ("BAD 10 5", "not an integer constraint", "MINIMUM_VALUE"),
        ("20 10 5", "minimum constraint exceeds", "MINIMUM_VALUE"),
        ("0 10 20", "default value is outside", "DEFAULT_VALUE"),
    ] {
        let source = format!(
            "COMMAND INST SET BIG_ENDIAN\n  PARAMETER VALUE 0 8 UINT {constraints}\n    {modifier}\n"
        );
        let result = parse_packet_file_resolved("constraints.txt", &source, "INST");
        let diagnostic = result
            .diagnostics
            .iter()
            .find(|diagnostic| diagnostic.message.contains(message))
            .unwrap_or_else(|| panic!("{message}: {:?}", result.diagnostics));
        assert_eq!(diagnostic.location.path, Path::new("constraints.txt"));
        assert_eq!(
            (diagnostic.location.line, diagnostic.location.column),
            (2, 3)
        );
        assert!(result.diagnostics.iter().any(|diagnostic| {
            diagnostic.location.line == 3 && diagnostic.message.contains("requires one value")
        }));
    }

    let result = parse_packet_file_resolved(
        "constraints.txt",
        "COMMAND INST SET BIG_ENDIAN\n  PARAMETER VALUE 0 8 UINT 0 10 5\n    MINIMUM_VALUE 20\n      MINIMUM_VALUE\n",
        "INST",
    );
    let diagnostic = result
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.message.contains("minimum constraint exceeds"))
        .expect("reversed constraints");
    assert_eq!(
        (diagnostic.location.line, diagnostic.location.column),
        (3, 5)
    );
}

#[test]
fn unsupported_packet_templates_are_diagnosed_at_the_source() {
    let cases = [
        (
            "  COMMAND INST <% if false %> BIG_ENDIAN\n",
            "unsupported ERB control",
        ),
        (
            "  COMMAND INST <% (1..2).each do |i| %> BIG_ENDIAN\n",
            "unsupported ERB control",
        ),
        (
            "  <%= render \"_missing.txt\", locals: {id: 1 + 1} %>\n",
            "unsupported ERB expression",
        ),
        (
            "  <%= render \"_missing.txt\" %> trailing\n",
            "unsupported ERB expression",
        ),
        ("  <% (1..2).each do |i| %>\n", "unterminated ERB loop"),
        ("  <%= unknown %>\n", "unsupported ERB expression"),
        ("  <%= render \"_missing.txt\" %>\n", "cannot render"),
    ];
    for (source, message) in cases {
        let result = parse_packet_file_resolved("template.txt", source, "INST");
        let diagnostic = result
            .diagnostics
            .iter()
            .find(|diagnostic| diagnostic.message.contains(message))
            .unwrap_or_else(|| panic!("{message}: {:?}", result.diagnostics));
        assert_eq!(diagnostic.location.path, Path::new("template.txt"));
        assert_eq!(
            (diagnostic.location.line, diagnostic.location.column),
            (1, source[..source.find("<%").unwrap()].chars().count() + 1)
        );
    }

    let result = parse_packet_file_resolved(
        "template.txt",
        "# <% if ignored %>\n# render \"_missing.txt\"\nTELEMETRY INST STATUS BIG_ENDIAN\n",
        "INST",
    );
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
}

#[test]
fn fixture_template_constructs_are_supported_or_source_located() {
    fn count_erb_lines(path: &Path, counts: &mut (usize, usize, usize, usize)) {
        for entry in fs::read_dir(path).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if path.is_dir() {
                count_erb_lines(&path, counts);
                continue;
            }
            let is_text = path.extension().is_some_and(|extension| extension == "txt");
            let is_erb = path.extension().is_some_and(|extension| extension == "erb");
            if !is_text && !is_erb {
                continue;
            }
            let lines = fs::read_to_string(&path)
                .unwrap()
                .lines()
                .filter(|line| line.contains("<%"))
                .count();
            if is_text {
                let value = path.to_string_lossy();
                if value.contains("cmd_tlm") {
                    counts.0 += lines;
                } else if value.contains("tools") && !value.contains("screens") {
                    counts.1 += lines;
                } else if value.contains("screens") {
                    counts.2 += lines;
                }
            } else {
                counts.3 += lines;
            }
        }
    }
    let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/fixtures/cosmos-4.5.2");
    let mut inventory = (0, 0, 0, 0);
    count_erb_lines(&corpus, &mut inventory);
    assert_eq!(inventory, (29, 6, 19, 306));

    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/fixtures/cosmos-4.5.2/demo/targets/INST/screens");
    let ground = fixture.join("ground.txt");
    let ground_source = fs::read_to_string(&ground).unwrap();
    let result = parse_packet_file_resolved(&ground, &ground_source, "INST");
    for (line, marker, message) in [
        (10, "<% 11.times", "unsupported ERB control expression"),
        (12, "<%= 50 * x", "unsupported ERB expression"),
        (13, "<% end %>", "unsupported ERB control expression"),
    ] {
        let diagnostic = result
            .diagnostics
            .iter()
            .find(|diagnostic| {
                diagnostic.location.line == line && diagnostic.message.contains(message)
            })
            .unwrap_or_else(|| panic!("{line} {message}: {:?}", result.diagnostics));
        let source_line = ground_source.lines().nth(line - 1).unwrap();
        assert_eq!(diagnostic.location.path, ground);
        assert_eq!(
            diagnostic.location.column,
            source_line[..source_line.find(marker).unwrap()]
                .chars()
                .count()
                + 1
        );
    }

    let commanding = fixture.join("commanding.txt");
    let commanding_source = fs::read_to_string(&commanding).unwrap();
    let result = parse_packet_file_resolved(&commanding, &commanding_source, "INST");
    let line = 35;
    let source_line = commanding_source.lines().nth(line - 1).unwrap();
    let diagnostic = result
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.location.line == line)
        .expect("filesystem expression diagnostic");
    assert!(diagnostic.message.contains("unsupported ERB expression"));
    assert_eq!(diagnostic.location.path, commanding);
    assert_eq!(
        diagnostic.location.column,
        source_line[..source_line.find("<%= Dir").unwrap()]
            .chars()
            .count()
            + 1
    );

    let install_tools = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/fixtures/cosmos-4.5.2/install/tools/handbook_creator/templates");
    let handbook = install_tools.join("command_packets.html.erb");
    let handbook_source = fs::read_to_string(&handbook).unwrap();
    let document = parse_document(&handbook, &handbook_source);
    let diagnostic = document
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.location.line == 2)
        .expect("general Ruby ERB diagnostic");
    assert!(diagnostic
        .message
        .contains("unsupported ERB control expression"));
    assert_eq!(diagnostic.location.column, 1);
}

#[test]
fn malformed_template_blocks_report_their_original_locations() {
    let cases = [
        ("  <% end %>\n", "no matching supported loop"),
        (" \u{2003}<%# unfinished\n", "unterminated ERB comment"),
        (
            "  <%# ignored %> TELEMETRY INST STATUS BIG_ENDIAN\n",
            "unsupported text after ERB comment",
        ),
        ("  <% (1..2)each do |i| %>\n", "unsupported ERB control"),
        ("  <% (1..2)..each do |i| %>\n", "unsupported ERB control"),
        ("  <% (1..2).each do |1i| %>\n", "unsupported ERB control"),
        (
            "  <% (1..2).each do |VALUE| %>\n",
            "unsupported ERB control",
        ),
        ("  <% (1..2).each do |if| %>\n", "unsupported ERB control"),
    ];
    for (source, message) in cases {
        let result = parse_packet_file_resolved("invalid-template.txt", source, "INST");
        assert_eq!(
            result.diagnostics.len(),
            1,
            "{source}: {:?}",
            result.diagnostics
        );
        let diagnostic = &result.diagnostics[0];
        assert!(diagnostic.message.contains(message), "{diagnostic:?}");
        assert_eq!(diagnostic.location.path, Path::new("invalid-template.txt"));
        assert_eq!(
            (diagnostic.location.line, diagnostic.location.column),
            (1, 3)
        );
    }

    let result = parse_packet_file_resolved(
        "template.txt",
        "  <%# supported comment %>  \n\
         TELEMETRY INST STATUS BIG_ENDIAN\n\
         <% (1..2).each do |_item| %>\n\
         APPEND_ITEM VALUE<%= _item %> 8 UINT\n\
         <% end %>\n\
         <% (1..1).each do |\u{e9}| %>\n\
         APPEND_ITEM EXTRA<%= \u{e9} %> 8 UINT\n\
         <% end %>\n\
         <% (1..1).each do |i| %>\n\
         <% (1..2).each do |j| %>\n\
         APPEND_ITEM N<%= i %>_<%= j %> 8 UINT\n\
         <% end %>\n\
         <% end %>\n",
        "INST",
    );
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    assert_eq!(result.packets[0].items.len(), 5);
}

#[test]
fn malformed_loop_body_diagnostic_maps_to_original_line() {
    let result = parse_packet_file_resolved(
        "template.txt",
        "TELEMETRY INST STATUS BIG_ENDIAN\n\
         <% (1..2).each do |i| %>\n\
         \u{2003}APPEND_ITEM VALUE<%= i %> not_a_size UINT\n\
         <% end %>\n",
        "INST",
    );
    assert_eq!(result.diagnostics.len(), 2);
    for diagnostic in &result.diagnostics {
        assert!(diagnostic
            .message
            .contains("not a valid non-negative integer"));
        assert_eq!(diagnostic.location.path, Path::new("template.txt"));
        assert_eq!(
            (diagnostic.location.line, diagnostic.location.column),
            (3, 2)
        );
    }
}

#[test]
fn empty_loops_still_diagnose_unsupported_template_syntax() {
    let result = parse_packet_file_resolved(
        "empty-loop.txt",
        "<% (2..1).each do |i| %>\n\
         \u{2003}<% (1..2).each do |j| %>\n\
         \u{2003}\u{2003}<%= unsupported_expression %>\n\
         <% end %>\n\
         <% end %>\n\
         TELEMETRY INST STATUS BIG_ENDIAN\n",
        "INST",
    );
    assert_eq!(result.diagnostics.len(), 1, "{:?}", result.diagnostics);
    assert!(result.diagnostics[0]
        .message
        .contains("unsupported ERB expression"));
    assert_eq!(
        result.diagnostics[0].location.path,
        Path::new("empty-loop.txt")
    );
    assert_eq!(
        (
            result.diagnostics[0].location.line,
            result.diagnostics[0].location.column
        ),
        (3, 3)
    );
    assert_eq!(result.packets.len(), 1);
}

#[test]
fn empty_loops_do_not_execute_partial_renders_or_interpolations() {
    let result = parse_packet_file_resolved(
        "empty-loop.txt",
        "<% (2..1).each do |i| %>\n\
         <%= render \"_not_present.txt\" %>\n\
         APPEND_ITEM <%= @target_name %> 8 UINT\n\
         <% end %>\n\
         TELEMETRY INST STATUS BIG_ENDIAN\n",
        "MULTILINE\nVALUE",
    );
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    assert_eq!(result.packets.len(), 1);
}

#[test]
fn partial_template_errors_keep_the_partial_path() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/fixtures/cosmos-4.5.2/demo/targets/INST/cmd_tlm/template.txt");
    let result = parse_packet_file_resolved(
        &path,
        "COMMAND INST TEST BIG_ENDIAN\n  <%= render \"_ccsds_cmd.txt\" %>\n",
        "INST",
    );
    let diagnostic = result
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.message.contains("unsupported ERB expression"))
        .expect("missing partial local");
    assert!(diagnostic.location.path.ends_with("_ccsds_cmd.txt"));
    assert_eq!(diagnostic.location.line, 9);
    assert!(source_at(&diagnostic.location).starts_with("<%= id %>"));

    let recursive_path = path.with_file_name("_ccsds_cmd.txt");
    let result = parse_packet_file_resolved(
        &recursive_path,
        "  <%= render \"_ccsds_cmd.txt\" %>\n",
        "INST",
    );
    assert_eq!(result.diagnostics.len(), 1);
    assert!(result.diagnostics[0].message.contains("recursive render"));
    assert_eq!(result.diagnostics[0].location.path, recursive_path);
    assert_eq!(
        (
            result.diagnostics[0].location.line,
            result.diagnostics[0].location.column
        ),
        (1, 3)
    );

    let result = parse_packet_file_resolved(
        &recursive_path,
        "  <%= render \"../cmd_tlm/_ccsds_cmd.txt\" %>\n",
        "INST",
    );
    assert_eq!(result.diagnostics.len(), 1);
    assert!(result.diagnostics[0].message.contains("recursive render"));
    assert_eq!(result.diagnostics[0].location.path, recursive_path);
}

#[test]
fn inline_template_errors_point_to_the_offending_expression() {
    let lines = [
        " \u{2003}APPEND_ITEM <%= @target_name %>_<%= missing %> 8 UINT",
        " \u{2003}COMMAND INST STATUS BIG_ENDIAN \"text <% if true %>\"",
        " \u{2003}APPEND_ITEM <%= unfinished",
    ];
    for (line, marker) in lines
        .into_iter()
        .zip(["<%= missing", "<% if", "<%= unfinished"])
    {
        let result = parse_packet_file_resolved("inline.txt", line, "LONG_TARGET");
        let diagnostic = result
            .diagnostics
            .iter()
            .find(|diagnostic| diagnostic.message.contains("unsupported ERB"))
            .unwrap_or_else(|| panic!("{line}: {:?}", result.diagnostics));
        assert_eq!(diagnostic.location.path, Path::new("inline.txt"));
        assert_eq!(diagnostic.location.line, 1);
        assert_eq!(
            diagnostic.location.column,
            line[..line.find(marker).unwrap()].chars().count() + 1
        );
    }
}

#[test]
fn malformed_render_syntax_and_partial_names_point_to_the_render() {
    let cases = [
        ("  <% render \"_part.txt\" %>", "unsupported ERB control"),
        (
            " \u{2003}<%= render \"_part.txt\", locals: {1bad: 1} %>",
            "unsupported ERB expression",
        ),
        (
            "  <%= render \"_part.txt\", locals: {VALUE: 1} %>",
            "unsupported ERB expression",
        ),
        (
            "  <%= render \"_part.txt\", locals: {if: 1} %>",
            "unsupported ERB expression",
        ),
        (
            "  <%= render \"not_a_partial.txt\" %>",
            "must begin with an underscore",
        ),
    ];
    for (line, message) in cases {
        let result = parse_packet_file_resolved("renders.txt", line, "INST");
        assert_eq!(
            result.diagnostics.len(),
            1,
            "{line}: {:?}",
            result.diagnostics
        );
        let diagnostic = &result.diagnostics[0];
        assert!(
            diagnostic.message.contains(message),
            "{line}: {diagnostic:?}"
        );
        assert_eq!(diagnostic.location.path, Path::new("renders.txt"));
        assert_eq!(
            (diagnostic.location.line, diagnostic.location.column),
            (1, line[..line.find("<%").unwrap()].chars().count() + 1)
        );
    }

    let result = parse_packet_file_resolved(
        "empty-loop.txt",
        "<% (2..1).each do |i| %>\n  <%= render \"not_a_partial.txt\" %>\n<% end %>\n",
        "INST",
    );
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
}

#[test]
#[cfg(target_pointer_width = "64")]
fn appended_item_offset_overflow_is_reported_at_the_item() {
    let source = "TELEMETRY INST STATUS BIG_ENDIAN\n  ITEM FIRST 9223372036854775807 1 UINT\n \u{2003}APPEND_ITEM SECOND 8 UINT\n";
    let result = parse_packet_file_resolved("overflow.txt", source, "INST");
    let diagnostic = result
        .diagnostics
        .iter()
        .find(|diagnostic| {
            diagnostic
                .message
                .contains("item bit offset exceeds the supported range")
        })
        .expect("offset overflow diagnostic");
    assert_eq!(diagnostic.location.path, Path::new("overflow.txt"));
    assert_eq!(
        (diagnostic.location.line, diagnostic.location.column),
        (3, 3)
    );
    assert_eq!(result.packets[0].items.len(), 1);
}

#[test]
fn nested_partial_name_errors_point_inside_the_partial() {
    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("system clock")
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "starweaves-partial-name-{}-{nonce}",
        std::process::id()
    ));
    fs::create_dir(&root).expect("create isolated directory");
    let source_path = root.join("main.txt");
    let partial = root.join("_nested.txt");
    fs::write(&partial, " \u{2003}<%= render \"invalid.txt\" %>\n").unwrap();
    fs::write(root.join("invalid.txt"), "APPEND_ITEM INJECTED 8 UINT\n").unwrap();
    let result = parse_packet_file_resolved(
        &source_path,
        "TELEMETRY INST STATUS BIG_ENDIAN\n  <%= render \"_nested.txt\" %>\n",
        "INST",
    );
    fs::write(&partial, "APPEND_ITEM VALUE<%= é %> 8 UINT\n").unwrap();
    let valid_result = parse_packet_file_resolved(
        &source_path,
        "TELEMETRY INST STATUS BIG_ENDIAN\n  <%= render \"_nested.txt\", locals: {é: 2} %>\n",
        "INST",
    );
    fs::remove_dir_all(&root).expect("remove isolated directory");
    assert_eq!(result.diagnostics.len(), 1, "{:?}", result.diagnostics);
    let diagnostic = &result.diagnostics[0];
    assert!(diagnostic.message.contains("must begin with an underscore"));
    assert_eq!(diagnostic.location.path, partial);
    assert_eq!(
        (diagnostic.location.line, diagnostic.location.column),
        (1, 3)
    );
    assert!(result.packets[0].items.is_empty());
    assert!(
        valid_result.diagnostics.is_empty(),
        "{:?}",
        valid_result.diagnostics
    );
    assert_eq!(valid_result.packets[0].items[0].name, "VALUE2");
}

#[test]
fn nested_partial_loop_diagnostics_keep_original_locations() {
    let nonce = SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock")
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "starweaves-nested-partial-loop-{}-{nonce}",
        std::process::id()
    ));
    fs::create_dir(&root).expect("create isolated directory");
    let main = root.join("main.txt");
    let outer = root.join("_outer.txt");
    let inner = root.join("_inner.txt");
    fs::write(
        &outer,
        "  <% (1..2).each do |i| %>\n  <%= render \"_inner.txt\", locals: {id: 1} %>\n  <% end %>\n",
    )
    .unwrap();
    fs::write(
        &inner,
        " \u{2003}APPEND_ITEM VALUE<%= id %> invalid UINT\n  <%= unsupported %>\n",
    )
    .unwrap();
    let result = parse_packet_file_resolved(
        &main,
        "TELEMETRY INST STATUS BIG_ENDIAN\n  <%= render \"_outer.txt\" %>\n",
        "INST",
    );
    fs::remove_dir_all(&root).expect("remove isolated project");

    let malformed: Vec<_> = result
        .diagnostics
        .iter()
        .filter(|diagnostic| {
            diagnostic
                .message
                .contains("not a valid non-negative integer")
        })
        .collect();
    assert_eq!(malformed.len(), 2, "{:?}", result.diagnostics);
    for diagnostic in malformed {
        assert_eq!(diagnostic.location.path, inner);
        assert_eq!(
            (diagnostic.location.line, diagnostic.location.column),
            (1, 3)
        );
    }

    let unsupported: Vec<_> = result
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.message.contains("unsupported ERB expression"))
        .collect();
    assert_eq!(unsupported.len(), 2, "{:?}", result.diagnostics);
    for diagnostic in unsupported {
        assert_eq!(diagnostic.location.path, inner);
        assert_eq!(
            (diagnostic.location.line, diagnostic.location.column),
            (2, 3)
        );
    }

    fs::create_dir(&root).expect("recreate isolated directory");
    fs::write(&outer, "  <%= render \"_missing.txt\" %>\n").unwrap();
    let missing = parse_packet_file_resolved(
        &main,
        "TELEMETRY INST STATUS BIG_ENDIAN\n  <%= render \"_outer.txt\" %>\n",
        "INST",
    );
    fs::remove_dir_all(&root).expect("remove recreated project");
    let diagnostic = missing
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.message.contains("cannot render"))
        .expect("nested missing partial diagnostic");
    assert_eq!(diagnostic.location.path, outer);
    assert_eq!(
        (diagnostic.location.line, diagnostic.location.column),
        (1, 3)
    );
}

#[test]
fn nested_tool_partial_diagnostics_keep_partial_locations() {
    let nonce = SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock")
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "starweaves-nested-tool-partial-{}-{nonce}",
        std::process::id()
    ));
    let system = root.join("system").join("system.txt");
    let tool = root.join("tools").join("example").join("example.txt");
    let outer = tool.with_file_name("_outer.txt");
    let inner = tool.with_file_name("_inner.txt");
    fs::create_dir_all(system.parent().unwrap()).unwrap();
    fs::create_dir_all(tool.parent().unwrap()).unwrap();
    fs::write(&system, "").unwrap();
    fs::write(&tool, "<%= render \"_outer.txt\" %>\n").unwrap();
    fs::write(&outer, "TITLE valid\n  <%= render \"_inner.txt\" %>\n").unwrap();
    fs::write(&inner, " \u{2003}UNKNOWN value\n  <%= unsupported %>\n").unwrap();

    let loaded = load_project_model(&root);
    let unknown = loaded
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.message.contains("unknown tool keyword"))
        .expect("unknown keyword diagnostic");
    assert_eq!(unknown.location.path, inner);
    assert_eq!((unknown.location.line, unknown.location.column), (1, 3));
    let unsupported = loaded
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.message.contains("unsupported ERB expression"))
        .expect("unsupported ERB diagnostic");
    assert_eq!(unsupported.location.path, inner);
    assert_eq!(
        (unsupported.location.line, unsupported.location.column),
        (2, 3)
    );

    fs::write(&outer, "  <%= render \"_missing.txt\" %>\n").unwrap();
    let missing = load_project_model(&root);
    fs::remove_dir_all(&root).expect("remove isolated project");
    let diagnostic = missing
        .diagnostics
        .iter()
        .find(|diagnostic| {
            diagnostic
                .message
                .contains("cannot read configuration file")
        })
        .expect("nested missing tool partial diagnostic");
    assert_eq!(diagnostic.location.path, outer);
    assert_eq!(
        (diagnostic.location.line, diagnostic.location.column),
        (1, 3)
    );
}

#[test]
fn project_load_diagnostics_preserve_source_and_missing_file_locations() {
    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("system clock")
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "starweaves-diagnostics-{}-{nonce}",
        std::process::id()
    ));
    fs::create_dir(&root).expect("create isolated project");
    let system = root.join("system").join("system.txt");
    let target = root.join("targets").join("INST").join("target.txt");
    let packet = root
        .join("targets")
        .join("INST")
        .join("cmd_tlm")
        .join("invalid.txt");
    let tool = root.join("tools").join("example").join("example.txt");
    let partial = tool.with_file_name("_partial.txt");
    let system_target = root.join("targets").join("SYSTEM").join("target.txt");
    let system_meta = system_target
        .parent()
        .unwrap()
        .join("cmd_tlm")
        .join("meta.txt");
    for (path, contents) in [
            (&system, "DECLARE_TARGET INST\nDECLARE_TARGET ABSENT\nDECLARE_TARGET SYSTEM\n"),
            (&target, "COMMANDS missing.txt\nTELEMETRY invalid.txt missing.xtce\n"),
            (&system_target, "TELEMETRY meta.txt\n"),
            (&system_meta, "TELEMETRY SYSTEM META BIG_ENDIAN\n  APPEND_ID_ITEM PKTID 16 UINT 1\n"),
            (
                &packet,
                "TELEMETRY INST STATUS BIG_ENDIAN\n \u{2003}APPEND_ITEM TEMP bad UINT\n  SELECT_TELEMETRY INST MISSING\n",
            ),
            (&tool, "<%= render \"_partial.txt\" %>\n"),
            (
                &partial,
                " \u{2003}<%= render \"_missing.txt\" %>\n  TITLE \"unfinished\n  BOGUS value\n",
            ),
        ] {
            fs::create_dir_all(path.parent().unwrap()).expect("create fixture directory");
            fs::write(path, contents).expect("write fixture");
        }

    let loaded = load_project_model(&root);
    fs::write(&system, "DECLARE_TARGET INST\n").expect("remove SYSTEM declaration");
    fs::write(&system_target, "").expect("clear SYSTEM target configuration");
    fs::remove_file(&system_meta).expect("remove invalid SYSTEM metadata");
    let without_system_target = load_project_model(&root);
    fs::remove_dir_all(&root).expect("remove isolated project");
    assert!(loaded.project.is_some());
    for (message, path, line, column) in [
        (
            "target 'ABSENT' has no target.txt",
            root.join("targets").join("ABSENT").join("target.txt"),
            1,
            1,
        ),
        (
            "cannot read packet definition",
            packet.with_file_name("missing.txt"),
            1,
            1,
        ),
        ("not a valid non-negative integer", packet.clone(), 2, 3),
        ("override references unknown packet", packet.clone(), 3, 3),
        ("cannot read configuration file", partial.clone(), 1, 3),
        ("unterminated quoted string", partial.clone(), 2, 9),
        ("unknown tool keyword", partial.clone(), 3, 3),
        ("invalid offset or size", system_meta.clone(), 2, 3),
    ] {
        let diagnostic = loaded
            .diagnostics
            .iter()
            .find(|diagnostic| diagnostic.message.contains(message))
            .unwrap_or_else(|| panic!("{message}: {:?}", loaded.diagnostics));
        assert_eq!(diagnostic.location.path, path, "{diagnostic:?}");
        assert_eq!(diagnostic.severity, DiagnosticSeverity::Error);
        assert_eq!(
            (diagnostic.location.line, diagnostic.location.column),
            (line, column)
        );
        if message == "cannot read configuration file" {
            assert!(diagnostic.message.contains("_missing.txt"));
        }
        let missing_xtce = packet.with_file_name("missing.xtce");
        assert!(loaded.diagnostics.iter().any(|diagnostic| {
            diagnostic.message.contains("cannot read packet definition")
                && diagnostic.location.path == missing_xtce
                && (diagnostic.location.line, diagnostic.location.column) == (1, 1)
        }));
    }
    let project = loaded.project.as_ref().unwrap();
    let system_model = &project.targets["SYSTEM"];
    let telemetry = system_model
        .packets
        .iter()
        .find(|packet| packet.kind == PacketKind::Telemetry && packet.name == "META")
        .expect("fallback SYSTEM META telemetry");
    assert_eq!(telemetry.origin, ModelOrigin::SystemMetaTelemetry);
    assert_eq!(telemetry.location.path, system_meta);
    assert_eq!((telemetry.location.line, telemetry.location.column), (2, 3));
    let command = system_model
        .packets
        .iter()
        .find(|packet| packet.kind == PacketKind::Command && packet.name == "META")
        .expect("fallback SYSTEM META command");
    assert_eq!(command.origin, ModelOrigin::SystemMetaCommand);
    assert_eq!(command.location, telemetry.location);
    let missing = without_system_target
        .diagnostics
        .iter()
        .find(|diagnostic| {
            diagnostic
                .message
                .contains("TELEMETRY SYSTEM META is missing")
        })
        .expect("missing SYSTEM META diagnostic");
    assert_eq!(missing.location.path, system);
    assert_eq!((missing.location.line, missing.location.column), (1, 1));
    let project = without_system_target.project.unwrap();
    assert!(project.targets.contains_key("SYSTEM"));
    for kind in [PacketKind::Telemetry, PacketKind::Command] {
        assert!(project.packets.iter().any(|packet| packet.kind == kind
            && packet.target == "SYSTEM"
            && packet.name == "META"));
    }
}

#[test]
fn implicit_system_target_loads_existing_files_without_inventing_a_source() {
    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("system clock")
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "starweaves-implicit-system-{}-{nonce}",
        std::process::id()
    ));
    let system = root.join("system").join("system.txt");
    let directory = root.join("targets").join("SYSTEM");
    let target_file = directory.join("target.txt");
    let meta = directory.join("cmd_tlm").join("meta.txt");
    let nested = directory.join("cmd_tlm").join("nested").join("extra.txt");
    let partial = nested.with_file_name("_fields.txt");
    let hidden = directory
        .join("cmd_tlm")
        .join(".hidden")
        .join("ignored.txt");
    let xtce = nested.with_file_name("reference.xtce");
    let groups = directory.join("cmd_tlm").join("limits_groups.txt");
    let tool = directory.join("tools").join("example").join("example.txt");
    fs::create_dir_all(system.parent().unwrap()).unwrap();
    fs::write(&system, " \u{2003}AUTO_DECLARE_TARGETS\n").unwrap();

    let missing_directory = load_project_model(&root);
    let discovery = missing_directory
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.message.contains("cannot discover targets"))
        .expect("missing targets directory diagnostic");
    assert_eq!(discovery.location.path, system);
    assert_eq!((discovery.location.line, discovery.location.column), (1, 3));
    let project = missing_directory.project.unwrap();
    let implicit = &project.config.targets["SYSTEM"];
    assert_eq!(implicit.path, None);
    assert_eq!(implicit.directory, directory);
    assert_eq!(implicit.location.path, system);
    assert_eq!((implicit.location.line, implicit.location.column), (1, 1));
    assert_eq!(
        implicit.origin,
        TargetOrigin::Implicit {
            location: SourceLocation {
                path: system.clone(),
                line: 1,
                column: 1
            }
        }
    );
    assert_eq!(project.targets["SYSTEM"].packets.len(), 2);
    assert!(project.targets["SYSTEM"].packets.iter().any(|packet| {
        packet.kind == PacketKind::Telemetry && packet.origin == ModelOrigin::SystemMetaTelemetry
    }));

    fs::create_dir_all(&directory).unwrap();
    let invalid_packet_directory = directory.join("cmd_tlm");
    fs::write(&invalid_packet_directory, "not a directory").unwrap();
    let invalid_directory = load_project_model(&root);
    let discovery = invalid_directory
        .diagnostics
        .iter()
        .find(|diagnostic| {
            diagnostic
                .message
                .contains("cannot discover packet definitions")
        })
        .expect("invalid packet directory diagnostic");
    assert_eq!(discovery.location.path, invalid_packet_directory);
    assert_eq!((discovery.location.line, discovery.location.column), (1, 1));
    fs::remove_file(&invalid_packet_directory).unwrap();

    for (path, contents) in [
            (&meta, "TELEMETRY SYSTEM META BIG_ENDIAN\n  APPEND_ID_ITEM PKTID 8 UINT 1\n  APPEND_ITEM CONFIG 256 STRING\n  APPEND_ITEM COSMOS_VERSION 240 STRING\n  APPEND_ITEM USER_VERSION 240 STRING\n  APPEND_ITEM RUBY_VERSION 240 STRING\n"),
            (&nested, "TELEMETRY SYSTEM EXTRA BIG_ENDIAN\n<%= render \"_fields.txt\" %>\n"),
            (&partial, "APPEND_ITEM VALUE 8 UINT\n"),
            (&hidden, "this invalid file must not be loaded\n"),
            (&groups, "LIMITS_GROUP META_GROUP\n  LIMITS_GROUP_ITEM SYSTEM META PKTID\n"),
            (&tool, "TITLE \"System tool\"\n"),
        ] {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, contents).unwrap();
        }
    let no_target_file = load_project_model(&root);
    assert!(
        no_target_file.diagnostics.is_empty(),
        "{:?}",
        no_target_file.diagnostics
    );
    let project = no_target_file.project.unwrap();
    let target = &project.targets["SYSTEM"];
    assert_eq!(target.config.path, None);
    assert_eq!(target.packets.len(), 3);
    assert!(target
        .packets
        .iter()
        .any(|packet| packet.kind == PacketKind::Telemetry
            && packet.origin == ModelOrigin::Source
            && packet.location.path == meta));
    let extra = target
        .packets
        .iter()
        .find(|packet| packet.name == "EXTRA")
        .unwrap();
    assert_eq!(extra.location.path, nested);
    assert_eq!(
        extra
            .items
            .iter()
            .find(|item| item.name == "VALUE")
            .unwrap()
            .location
            .path,
        partial
    );
    assert_eq!(project.limits_groups.len(), 1);
    assert!(project
        .config
        .tools
        .iter()
        .any(|entry| entry.path == tool && entry.target.as_deref() == Some("SYSTEM")));

    fs::write(&xtce, include_str!("../../../phase0/xtce-basic.xtce")).unwrap();
    let loaded_xtce = load_project_model(&root);
    assert!(
        loaded_xtce.diagnostics.is_empty(),
        "{:?}",
        loaded_xtce.diagnostics
    );
    let project = loaded_xtce.project.unwrap();
    let packet = project
        .packets
        .iter()
        .find(|packet| packet.target == "SYSTEM" && packet.name == "STATUS")
        .unwrap();
    assert_eq!(packet.location.path, xtce);
    assert_eq!((packet.location.line, packet.location.column), (13, 7));
    let item = packet
        .items
        .iter()
        .find(|item| item.name == "TEMP")
        .unwrap();
    assert_eq!(item.location.path, xtce);
    assert_eq!((item.location.line, item.location.column), (15, 11));
    fs::write(&xtce, include_str!("../../../phase0/xtce-command.xtce")).unwrap();
    let loaded_command = load_project_model(&root);
    assert!(
        loaded_command.diagnostics.is_empty(),
        "{:?}",
        loaded_command.diagnostics
    );
    let project = loaded_command.project.unwrap();
    let packet = project
        .packets
        .iter()
        .find(|packet| {
            packet.target == "SYSTEM" && packet.kind == PacketKind::Command && packet.name == "SET"
        })
        .unwrap();
    assert_eq!(packet.location.path, xtce);
    assert_eq!((packet.location.line, packet.location.column), (17, 7));
    assert_eq!(packet.items[0].location.path, xtce);
    assert_eq!(
        (
            packet.items[0].location.line,
            packet.items[0].location.column
        ),
        (25, 13)
    );
    fs::write(
        &xtce,
        "<SpaceSystem name=\"INST\">\n  <CommandMetaData><MetaCommandSet><MetaCommand name=\"SET\"><UnsupportedInheritance/></MetaCommand></MetaCommandSet></CommandMetaData>\n</SpaceSystem>\n",
    )
    .unwrap();
    let unsupported = load_project_model(&root);
    let diagnostic = unsupported
        .diagnostics
        .iter()
        .find(|diagnostic| {
            diagnostic
                .message
                .contains("unsupported XTCE element 'UnsupportedInheritance'")
        })
        .expect("unsupported XTCE element diagnostic");
    assert_eq!(diagnostic.location.path, xtce);
    assert_eq!(
        (diagnostic.location.line, diagnostic.location.column),
        (2, 60)
    );
    fs::remove_file(&xtce).unwrap();

    fs::write(&system, "DECLARE_TARGET SYSTEM\n").unwrap();
    let explicit_without_file = load_project_model(&root);
    assert!(
        explicit_without_file.diagnostics.is_empty(),
        "{:?}",
        explicit_without_file.diagnostics
    );
    let target = &explicit_without_file.project.unwrap().config.targets["SYSTEM"];
    assert_eq!(target.path, None);
    assert_eq!(target.origin, TargetOrigin::Configured);
    assert_eq!(target.location.path, system);
    assert_eq!((target.location.line, target.location.column), (1, 1));

    fs::write(&system, "AUTO_DECLARE_TARGETS\n").unwrap();
    fs::write(&target_file, "TELEMETRY meta.txt\n").unwrap();
    let with_target_file = load_project_model(&root);
    assert!(
        with_target_file.diagnostics.is_empty(),
        "{:?}",
        with_target_file.diagnostics
    );
    let project = with_target_file.project.unwrap();
    assert_eq!(project.targets["SYSTEM"].packets.len(), 2);
    let target = &project.config.targets["SYSTEM"];
    assert_eq!(target.path.as_ref(), Some(&target_file));
    assert_eq!(target.location.path, target_file);
    assert!(matches!(target.origin, TargetOrigin::Implicit { .. }));
    assert_eq!(target.telemetry_files, ["meta.txt"]);

    fs::write(&system, "DECLARE_TARGET SYSTEM\n").unwrap();
    let explicit = load_project_model(&root);
    assert!(
        explicit.diagnostics.is_empty(),
        "{:?}",
        explicit.diagnostics
    );
    assert_eq!(
        explicit.project.unwrap().config.targets["SYSTEM"].origin,
        TargetOrigin::Configured
    );

    let alias_directory = root.join("targets").join("INST");
    let alias_meta = alias_directory.join("cmd_tlm").join("meta.txt");
    fs::create_dir_all(alias_meta.parent().unwrap()).unwrap();
    fs::write(alias_directory.join("target.txt"), "TELEMETRY meta.txt\n").unwrap();
    fs::write(
        &alias_meta,
        fs::read_to_string(&meta).unwrap().replace("SYSTEM", "INST"),
    )
    .unwrap();
    fs::write(&system, "DECLARE_TARGET INST SYSTEM\n").unwrap();
    let aliased = load_project_model(&root);
    assert!(aliased.diagnostics.is_empty(), "{:?}", aliased.diagnostics);
    let project = aliased.project.unwrap();
    assert_eq!(project.config.targets["SYSTEM"].directory, alias_directory);
    assert_eq!(
        project.config.targets["SYSTEM"].origin,
        TargetOrigin::Configured
    );
    assert!(project.targets["SYSTEM"]
        .packets
        .iter()
        .any(|packet| packet.kind == PacketKind::Telemetry && packet.location.path == alias_meta));
    fs::remove_dir_all(&root).expect("remove isolated project");
}

#[test]
fn ruby_like_packet_lines_are_diagnosed_at_their_source() {
    let source = "TELEMETRY INST STATUS BIG_ENDIAN\n \u{2003}if true\n  value\n";
    let result = parse_packet_file_resolved("packet.txt", source, "INST");
    assert_eq!(result.diagnostics.len(), 2, "{:?}", result.diagnostics);
    for (index, diagnostic) in result.diagnostics.iter().enumerate() {
        assert!(diagnostic.message.contains("unknown packet keyword"));
        assert_eq!(diagnostic.location.path, Path::new("packet.txt"));
        assert_eq!(
            (diagnostic.location.line, diagnostic.location.column),
            (index + 2, 3)
        );
    }
}

#[test]
fn item_modifiers_without_an_item_report_their_locations() {
    let source = "  UNITS Volts V\nTELEMETRY INST STATUS BIG_ENDIAN\n  STATE ON 1\n  MINIMUM_VALUE 0\n  APPEND_ITEM VALUE 8 UINT\n  UNITS Volts V\n";
    let result = parse_packet_file_resolved("orphan-modifiers.txt", source, "INST");
    for (line, keyword) in [(1, "UNITS"), (3, "STATE"), (4, "MINIMUM_VALUE")] {
        let diagnostic = result
            .diagnostics
            .iter()
            .find(|diagnostic| {
                diagnostic.location.line == line
                    && diagnostic
                        .message
                        .contains(&format!("{keyword} has no current item"))
            })
            .unwrap_or_else(|| panic!("{keyword}: {:?}", result.diagnostics));
        assert_eq!(diagnostic.location.path, Path::new("orphan-modifiers.txt"));
        assert_eq!(diagnostic.location.column, 3);
    }
    assert_eq!(result.diagnostics.len(), 3);
    assert!(result.packets[0].items[0].units.is_some());
}

#[test]
fn limits_groups_are_loaded_from_selected_mixed_and_nested_packet_files() {
    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("system clock")
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "starweaves-group-files-{}-{nonce}",
        std::process::id()
    ));
    let system = root.join("system").join("system.txt");
    let target = root.join("targets").join("INST").join("target.txt");
    let folder = target.parent().unwrap().join("cmd_tlm");
    let first = folder.join("first.txt");
    let second = folder.join("nested").join("second.txt");
    let partial = second.with_file_name("_groups.txt");
    let ignored = folder.join("ignored.txt");
    let meta = root
        .join("targets")
        .join("SYSTEM")
        .join("cmd_tlm")
        .join("meta.txt");
    for (path, source) in [
        (&system, "DECLARE_TARGET INST\n"),
        (&target, "TELEMETRY first.txt\nCOMMANDS nested/second.txt\n"),
        (&first, "TELEMETRY INST STATUS BIG_ENDIAN\n  APPEND_ITEM VALUE 8 UINT\nLIMITS_GROUP MIXED\n  LIMITS_GROUP_ITEM INST STATUS VALUE\n"),
        (&second, "LIMITS_GROUP_ITEM INST STATUS VALUE\nLIMITS_GROUP mixed\n<%= render \"_groups.txt\" %>\n"),
        (&partial, "  LIMITS_GROUP_ITEM INST STATUS VALUE\n"),
        (&ignored, "LIMITS_GROUP IGNORED\n"),
        (&meta, "TELEMETRY SYSTEM META BIG_ENDIAN\n  APPEND_ID_ITEM PKTID 8 UINT 1\n  APPEND_ITEM CONFIG 256 STRING\n  APPEND_ITEM COSMOS_VERSION 240 STRING\n  APPEND_ITEM USER_VERSION 240 STRING\n  APPEND_ITEM RUBY_VERSION 240 STRING\n"),
    ] {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, source).unwrap();
    }
    let loaded = load_project_model(&root);
    fs::remove_dir_all(&root).expect("remove isolated project");
    assert!(loaded.diagnostics.is_empty(), "{:?}", loaded.diagnostics);
    let project = loaded.project.unwrap();
    assert_eq!(project.limits_groups.len(), 1);
    let group = &project.limits_groups[0];
    assert_eq!(group.name, "MIXED");
    assert_eq!(group.location.path, first);
    assert_eq!(group.items.len(), 3);
    assert_eq!(group.items[0].location.path, first);
    assert_eq!(group.items[1].location.path, second);
    assert_eq!(group.items[2].location.path, partial);
    assert!(group.items.iter().all(|item| item.item == "VALUE"));
}

#[test]
fn limits_groups_follow_explicit_target_declaration_order() {
    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("system clock")
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "starweaves-group-target-order-{}-{nonce}",
        std::process::id()
    ));
    let system = root.join("system").join("system.txt");
    fs::create_dir_all(system.parent().unwrap()).unwrap();
    fs::write(&system, "DECLARE_TARGET ZETA\nDECLARE_TARGET ALPHA\n").unwrap();
    for name in ["ZETA", "ALPHA"] {
        let target = root.join("targets").join(name);
        fs::create_dir_all(target.join("cmd_tlm")).unwrap();
        fs::write(target.join("target.txt"), "TELEMETRY packets.txt\n").unwrap();
        fs::write(
            target.join("cmd_tlm").join("packets.txt"),
            "TELEMETRY <%= @target_name %> STATUS BIG_ENDIAN\n  APPEND_ITEM VALUE 8 UINT\nLIMITS_GROUP SHARED\n  LIMITS_GROUP_ITEM <%= @target_name %> STATUS VALUE\n",
        )
        .unwrap();
    }

    let system_packets = root.join("targets").join("SYSTEM").join("cmd_tlm");
    fs::create_dir_all(&system_packets).unwrap();
    fs::write(system_packets.join("meta.txt"), "TELEMETRY SYSTEM META BIG_ENDIAN\n  APPEND_ID_ITEM PKTID 8 UINT 1\n  APPEND_ITEM CONFIG 256 STRING\n  APPEND_ITEM COSMOS_VERSION 240 STRING\n  APPEND_ITEM USER_VERSION 240 STRING\n  APPEND_ITEM RUBY_VERSION 240 STRING\n").unwrap();
    let loaded = load_project_model(&root);
    fs::write(&system, "AUTO_DECLARE_TARGETS\nDECLARE_TARGET ZETA\n").unwrap();
    let auto_loaded = load_project_model(&root);
    fs::write(&system, "DECLARE_TARGET ZETA ALIAS\nDECLARE_TARGET ALPHA\n").unwrap();
    let alias_loaded = load_project_model(&root);
    fs::write(&system, "DECLARE_TARGET ZETA ALIAS\nAUTO_DECLARE_TARGETS\n").unwrap();
    let alias_auto_loaded = load_project_model(&root);
    fs::write(&system, "AUTO_DECLARE_TARGETS\nDECLARE_TARGET ZETA ALIAS\n").unwrap();
    let auto_alias_loaded = load_project_model(&root);
    fs::write(
        &system,
        "DECLARE_TARGET ZETA nil\nDECLARE_TARGET ALPHA NULL\n",
    )
    .unwrap();
    let nil_alias_loaded = load_project_model(&root);
    fs::remove_dir_all(&root).expect("remove isolated project");
    assert!(loaded.diagnostics.is_empty(), "{:?}", loaded.diagnostics);
    let project = loaded.project.unwrap();
    let group = project
        .limits_groups
        .iter()
        .find(|group| group.name == "SHARED")
        .unwrap();
    let actual: Vec<_> = group
        .items
        .iter()
        .map(|item| serde_json::json!([item.target, item.packet, item.item]))
        .collect();
    let reference: serde_json::Value = serde_json::from_str(include_str!(
        "../../../corpus/golden/limits_group_target_order.json"
    ))
    .unwrap();
    assert_eq!(
        serde_json::json!(actual),
        reference["explicit"]["groups"]["SHARED"]
    );
    assert!(
        auto_loaded.diagnostics.is_empty(),
        "{:?}",
        auto_loaded.diagnostics
    );
    let auto_project = auto_loaded.project.unwrap();
    let auto_group = auto_project
        .limits_groups
        .iter()
        .find(|group| group.name == "SHARED")
        .unwrap();
    let auto_items: Vec<_> = auto_group
        .items
        .iter()
        .map(|item| serde_json::json!([item.target, item.packet, item.item]))
        .collect();
    assert_eq!(
        serde_json::json!(auto_items),
        reference["automatic"]["groups"]["SHARED"]
    );
    for (name, loaded) in [
        ("alias", alias_loaded),
        ("alias_before_auto", alias_auto_loaded),
        ("auto_before_alias", auto_alias_loaded),
        ("nil_alias", nil_alias_loaded),
    ] {
        assert!(loaded.diagnostics.is_empty(), "{:?}", loaded.diagnostics);
        let project = loaded.project.unwrap();
        assert_eq!(
            serde_json::json!(project.config.target_order),
            reference[name]["targets"]
        );
        let group = project
            .limits_groups
            .iter()
            .find(|group| group.name == "SHARED")
            .unwrap();
        let items: Vec<_> = group
            .items
            .iter()
            .map(|item| serde_json::json!([item.target, item.packet, item.item]))
            .collect();
        assert_eq!(
            serde_json::json!(items),
            reference[name]["groups"]["SHARED"]
        );
    }
}

#[test]
fn declared_target_filenames_and_aliases_match_ruby() {
    let reference: serde_json::Value =
        serde_json::from_str(include_str!("../../../corpus/golden/target_filenames.json")).unwrap();
    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("system clock")
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "starweaves-target-filenames-{}-{nonce}",
        std::process::id()
    ));
    for (name, source) in reference["files"].as_object().unwrap() {
        let path = name
            .split('/')
            .fold(root.clone(), |path, part| path.join(part));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, source.as_str().unwrap()).unwrap();
    }
    fs::create_dir_all(root.join("targets").join("EMPTY")).unwrap();
    let system = root.join("system").join("system.txt");
    fs::create_dir_all(system.parent().unwrap()).unwrap();
    for case in reference["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        fs::write(&system, case["system"].as_str().unwrap()).unwrap();
        let loaded = load_project_model(&root);
        if !case["error"].is_null() {
            let (message, path, column) = match name {
                "missing_custom" => (
                    "target file 'missing.txt' for target 'OTHER' does not exist",
                    system.clone(),
                    1,
                ),
                "invalid_custom" => (
                    "unknown target keyword 'UNKNOWN_FIELD'",
                    root.join("targets").join("INST").join("bad.txt"),
                    3,
                ),
                _ => panic!("unexpected failing case {name}"),
            };
            let diagnostic = loaded
                .diagnostics
                .iter()
                .find(|error| error.message.contains(message))
                .unwrap_or_else(|| panic!("{name}: {:?}", loaded.diagnostics));
            assert_eq!(diagnostic.location.path, path, "{name}");
            assert_eq!(
                (diagnostic.location.line, diagnostic.location.column),
                (1, column),
                "{name}"
            );
            if name == "missing_custom" {
                assert!(!loaded.project.unwrap().targets.contains_key("OTHER"));
            }
            continue;
        }
        assert!(
            loaded.diagnostics.is_empty(),
            "{name}: {:?}",
            loaded.diagnostics
        );
        let project = loaded.project.unwrap();
        let actual: Vec<_> = project
            .config
            .target_order
            .iter()
            .filter(|target| *target != "SYSTEM")
            .map(|name| {
                let target = &project.targets[name];
                let filename = target.config.path.as_ref().map(|path| {
                    path.strip_prefix(&target.config.directory)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/")
                });
                let packet_names = |kind| {
                    let mut names: Vec<_> = target
                        .packets
                        .iter()
                        .filter(|packet| packet.kind == kind)
                        .map(|packet| packet.name.as_str())
                        .collect();
                    names.sort_unstable();
                    names
                };
                serde_json::json!({
                    "name": name,
                    "filename": filename,
                    "packets": {
                        "telemetry": packet_names(PacketKind::Telemetry),
                        "command": packet_names(PacketKind::Command)
                    }
                })
            })
            .collect();
        assert_eq!(serde_json::json!(actual), case["targets"], "{name}");
        for target in project
            .config
            .targets
            .values()
            .filter(|target| target.path.is_some())
        {
            assert!(target.directory.ends_with(&target.original_name), "{name}");
            assert_eq!(
                target.location.path,
                *target.path.as_ref().unwrap(),
                "{name}"
            );
        }
    }
    fs::remove_dir_all(&root).expect("remove isolated project");
}

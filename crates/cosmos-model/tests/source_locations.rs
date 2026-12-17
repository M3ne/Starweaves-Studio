use cosmos_config::{parse_document, ConfigStatement, RawConfigBlock, SourceLocation};
use cosmos_model::{
    load_project_model, parse_packet_file_resolved, ConversionDefinition, ModelOrigin, PacketKind,
};
use std::{fs, path::Path};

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
            assert!(target.path.is_file());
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
    assert_eq!(document.statements[0].location.column, 3);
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

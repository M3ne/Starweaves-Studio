#!/usr/bin/env ruby

require "json"
require "tmpdir"
require "tempfile"

root = ENV.fetch("COSMOS_ROOT", "/cosmos")
ENV["COSMOS_USERPATH"] = File.join(root, "install")
ENV["COSMOS_NO_SIMPLECOV"] = "1"
$LOAD_PATH.unshift(File.join(root, "lib"))
require "cosmos"
require "cosmos/tools/launcher/launcher_config"
require "cosmos/tools/tlm_extractor/tlm_extractor_config"
require "cosmos/tools/table_manager/table_config"

def capture(name, context, source)
  error = nil
  case context
  when "system"
    Tempfile.create(["system", ".txt"]) do |file|
      file.write(source)
      file.flush
      begin
        Cosmos::System.instance.send(:reset_variables, file.path)
      rescue StandardError => exception
        error = exception
      end
    end
  when "target"
    Dir.mktmpdir("target-diagnostic") do |root|
      target_dir = File.join(root, "TEST")
      Dir.mkdir(target_dir)
      File.write(File.join(target_dir, "target.txt"), source)
      begin
        Cosmos::Target.new("TEST", nil, root)
      rescue StandardError => exception
        error = exception
      end
    end
  when "launcher_tool"
    Tempfile.create(["launcher", ".txt"]) do |file|
      file.write(source)
      file.flush
      begin
        Cosmos::LauncherConfig.new(file.path)
      rescue StandardError => exception
        error = exception
      end
    end
  when "extractor_tool"
    Tempfile.create(["extractor", ".txt"]) do |file|
      file.write(source)
      file.flush
      begin
        Cosmos::TlmExtractorConfig.new(file.path)
      rescue StandardError => exception
        error = exception
      end
    end
  when "table_tool"
    Tempfile.create(["table", ".txt"]) do |file|
      file.write(source)
      file.flush
      begin
        Cosmos::TableConfig.new.process_file(file.path)
      rescue StandardError => exception
        error = exception
      end
    end
  when "packet"
    Tempfile.create(["packet", ".txt"]) do |file|
      file.write(source)
      file.flush
      begin
        Cosmos::PacketConfig.new.process_file(file.path, "INST")
      rescue StandardError => exception
        error = exception
      end
    end
  else
    raise "Unknown context #{context}"
  end
  {
    "name" => name,
    "context" => context,
    "source" => source,
    "error" => error && {
      "class" => error.class.name,
      "message" => error.message.lines.first.to_s.strip,
      "line" => error.respond_to?(:line_number) ? error.line_number : nil
    }
  }
end

cases = [
  ["system_unknown_keyword", "system", "BOGUS value\n"],
  ["system_missing_port_value", "system", "PORT API\n"],
  ["system_invalid_port", "system", "PORT API nope\n"],
  ["system_hex_port", "system", "PORT API 0x1f90\n"],
  ["system_large_port", "system", "PORT API 999999\n"],
  ["target_unknown_keyword", "target", "BOGUS value\n"],
  ["target_missing_commands_file", "target", "COMMANDS\n"],
  ["target_extra_mode_argument", "target", "TLM_UNIQUE_ID_MODE value\n"],
  ["tool_unknown_keyword", "launcher_tool", "BOGUS value\n"],
  ["tool_missing_title", "launcher_tool", "TITLE\n"],
  ["tool_invalid_columns", "launcher_tool", "NUM_COLUMNS nope\n"],
  ["tool_invalid_font_size", "launcher_tool", "TOOL_FONT Arial nope\n"],
  ["launcher_tool_in_multitool", "launcher_tool", "MULTITOOL_START Group\n  TOOL \"LAUNCH Example\"\nMULTITOOL_END\n"],
  ["launcher_tool_multitool_arity", "launcher_tool", "MULTITOOL_START Group\n  TOOL Label \"LAUNCH Example\"\nMULTITOOL_END\n"],
  ["launcher_tool_unbalanced_parameters", "launcher_tool", "TOOL Label \"LAUNCH Example\" icon name\n"],
  ["launcher_tool_capture_without_predecessor", "launcher_tool", "DONT_CAPTURE_IO\n"],
  ["extractor_item_valid", "extractor_tool", "ITEM INST ADCS VALUE\n"],
  ["extractor_item_short", "extractor_tool", "ITEM INST ADCS\n"],
  ["extractor_item_invalid_type", "extractor_tool", "ITEM INST ADCS VALUE INVALID\n"],
  ["table_item_keyword", "table_tool", "ITEM INST ADCS VALUE\n"],
  ["table_one_dimensional_valid", "table_tool", "TABLE Example BIG_ENDIAN ONE_DIMENSIONAL\n"],
  ["table_one_dimensional_extra", "table_tool", "TABLE Example BIG_ENDIAN ONE_DIMENSIONAL rows extra\n"],
  ["table_two_dimensional_short", "table_tool", "TABLE Example BIG_ENDIAN TWO_DIMENSIONAL\n"],
  ["packet_unknown_keyword", "packet", "TELEMETRY INST STATUS BIG_ENDIAN\n  BOGUS value\n"],
  ["packet_invalid_bit_size", "packet", "TELEMETRY INST STATUS BIG_ENDIAN\n  APPEND_ITEM VALUE nope UINT\n"]
]

puts JSON.generate(cases.map { |name, context, source| capture(name, context, source) })

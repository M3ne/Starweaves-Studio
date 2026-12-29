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
  when "tool"
    Tempfile.create(["launcher", ".txt"]) do |file|
      file.write(source)
      file.flush
      begin
        Cosmos::LauncherConfig.new(file.path)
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
  ["tool_unknown_keyword", "tool", "BOGUS value\n"],
  ["tool_missing_title", "tool", "TITLE\n"],
  ["tool_invalid_columns", "tool", "NUM_COLUMNS nope\n"],
  ["tool_invalid_font_size", "tool", "TOOL_FONT Arial nope\n"],
  ["packet_unknown_keyword", "packet", "TELEMETRY INST STATUS BIG_ENDIAN\n  BOGUS value\n"],
  ["packet_invalid_bit_size", "packet", "TELEMETRY INST STATUS BIG_ENDIAN\n  APPEND_ITEM VALUE nope UINT\n"]
]

puts JSON.generate(cases.map { |name, context, source| capture(name, context, source) })

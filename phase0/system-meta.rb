#!/usr/bin/env ruby

require "json"
require "tempfile"

root = ENV.fetch("COSMOS_ROOT", "/cosmos")
ENV["COSMOS_USERPATH"] = File.join(root, "install")
ENV["COSMOS_NO_SIMPLECOV"] = "1"
$LOAD_PATH.unshift(File.join(root, "lib"))
require "cosmos"

_, error = Cosmos::System.load_configuration
raise error if error

valid = <<~CONFIG
  TELEMETRY SYSTEM META BIG_ENDIAN "Custom metadata"
    APPEND_ID_ITEM PKTID 8 UINT 1 "Packet Id"
    APPEND_ITEM CONFIG 256 STRING "Configuration Name"
    APPEND_ITEM COSMOS_VERSION 240 STRING "COSMOS Version"
    APPEND_ITEM USER_VERSION 240 STRING "User Project Version"
    APPEND_ITEM RUBY_VERSION 240 STRING "Ruby Version"
CONFIG
cases = {
  "missing" => "",
  "missing_item" => valid.lines.reject { |line| line.include?("USER_VERSION") }.join,
  "wrong_size" => valid.sub("PKTID 8 UINT", "PKTID 16 UINT"),
  "wrong_offset" => valid.sub("  APPEND_ID_ITEM", "  APPEND_ITEM PREFIX 8 UINT\n  APPEND_ID_ITEM"),
  "conflicting_command" => valid + "COMMAND SYSTEM META BIG_ENDIAN\n  APPEND_PARAMETER VALUE 8 UINT 0 1 0\n",
  "valid_extended" => valid + "  APPEND_ITEM EXTRA 8 UINT \"Extra\"\n",
  "explicit_reserved" => valid + "  APPEND_ITEM RECEIVED_COUNT 8 UINT \"Custom counter\"\n",
  "override_delete" => valid + "SELECT_TELEMETRY SYSTEM META\n  DELETE_ITEM CONFIG\n",
  "override_description" => valid + "SELECT_TELEMETRY SYSTEM META\n  SELECT_ITEM CONFIG\n    DESCRIPTION \"Updated configuration\"\n",
  "override_packet_and_item" => valid + <<~CONFIG
    SELECT_TELEMETRY SYSTEM META
      ALLOW_SHORT
      HAZARDOUS "Metadata update"
      DISABLE_MESSAGES
      HIDDEN
      META SOURCE "override file"
      SELECT_ITEM CONFIG
        DESCRIPTION "Overridden configuration"
        META CATEGORY "generated command"
  CONFIG
}

def snapshot(packet)
  {
    "description" => packet.description,
    "byte_order" => packet.default_endianness.to_s,
    "disabled" => packet.disabled,
    "allow_short" => packet.short_buffer_allowed,
    "hazardous" => packet.hazardous,
    "hazardous_description" => packet.hazardous_description,
    "disable_messages" => packet.messages_disabled,
    "hidden" => packet.hidden,
    "metadata" => packet.meta,
    "length_bits" => packet.defined_length_bits,
    "items" => packet.sorted_items.map { |item|
      {
        "name" => item.name,
        "bit_offset" => item.bit_offset,
        "bit_size" => item.bit_size,
        "data_type" => item.data_type.to_s,
        "id_value" => item.id_value,
        "description" => item.description,
        "metadata" => item.meta
      }
    }
  }
end

system = Cosmos::System.instance
config = system.instance_variable_get(:@config)
output = cases.map do |name, source|
  parsed = Cosmos::PacketConfig.new
  unless source.empty?
    Tempfile.create(["system-meta", ".txt"]) do |file|
      file.write(source)
      file.flush
      parsed.process_file(file.path, "SYSTEM")
    end
  end
  config.commands["SYSTEM"] = parsed.commands["SYSTEM"] || {}
  config.telemetry["SYSTEM"] = parsed.telemetry["SYSTEM"] || {}
  system.send(:setup_system_meta)
  {
    "name" => name,
    "source" => source,
    "telemetry" => snapshot(system.telemetry.packet("SYSTEM", "META")),
    "command" => snapshot(system.commands.packet("SYSTEM", "META"))
  }
end

puts JSON.generate(output)

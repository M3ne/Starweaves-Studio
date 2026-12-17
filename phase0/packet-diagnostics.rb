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

cases = {
  "unknown_keyword" => "TELEMETRY INST STATUS BIG_ENDIAN\n  BOGUS value\n",
  "missing_item_arguments" => "TELEMETRY INST STATUS BIG_ENDIAN\n  APPEND_ITEM VALUE\n",
  "invalid_bit_size" => "TELEMETRY INST STATUS BIG_ENDIAN\n  APPEND_ITEM VALUE nope UINT\n",
  "invalid_data_type" => "TELEMETRY INST STATUS BIG_ENDIAN\n  APPEND_ITEM VALUE 8 NONSENSE\n",
  "modifier_without_item" => "TELEMETRY INST STATUS BIG_ENDIAN\n  UNITS Volts V\n",
  "duplicate_item" => "TELEMETRY INST STATUS BIG_ENDIAN\n  APPEND_ITEM VALUE 8 UINT\n  APPEND_ITEM VALUE 8 UINT\n",
  "missing_packet_arguments" => "TELEMETRY INST\n",
  "unknown_override_packet" => "SELECT_TELEMETRY INST MISSING\n  DESCRIPTION text\n"
}

output = cases.map do |name, source|
  result = nil
  Tempfile.create(["packet-diagnostic", ".txt"]) do |file|
    file.write(source)
    file.flush
    begin
      Cosmos::PacketConfig.new.process_file(file.path, "INST")
    rescue StandardError => exception
      result = {
        "class" => exception.class.name,
        "message" => exception.message.lines.first.to_s.strip,
        "line" => exception.respond_to?(:line_number) ? exception.line_number : nil
      }
    end
  end
  { "name" => name, "source" => source, "error" => result }
end
puts JSON.generate(output)

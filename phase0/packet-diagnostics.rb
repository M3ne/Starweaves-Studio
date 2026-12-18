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
  "invalid_byte_order" => "TELEMETRY INST STATUS SIDEWAYS\n",
  "invalid_item_offset" => "TELEMETRY INST STATUS BIG_ENDIAN\n  ITEM VALUE invalid 8 UINT\n",
  "missing_item_type" => "TELEMETRY INST STATUS BIG_ENDIAN\n  APPEND_ITEM VALUE 8\n",
  "unknown_item_keyword" => "TELEMETRY INST STATUS BIG_ENDIAN\n  APPEND_ITEM VALUE 8 UINT\n  UNKNOWN_MODIFIER value\n",
  "modifier_without_item" => "TELEMETRY INST STATUS BIG_ENDIAN\n  UNITS Volts V\n",
  "duplicate_item" => "TELEMETRY INST STATUS BIG_ENDIAN\n  APPEND_ITEM VALUE 8 UINT\n  APPEND_ITEM VALUE 8 UINT\n",
  "duplicate_fixed" => "TELEMETRY INST STATUS BIG_ENDIAN\n  ITEM VALUE 64 16 UINT \"old\"\n  ITEM VALUE 0 8 UINT \"new\"\n  APPEND_ITEM NEXT 8 UINT\n",
  "duplicate_description" => "TELEMETRY INST STATUS BIG_ENDIAN\n  APPEND_ITEM VALUE 8 UINT \"old\"\n  UNITS Volts V\n  APPEND_ITEM VALUE 16 UINT \"new\"\n  UNITS Amperes A\n",
  "duplicate_case" => "TELEMETRY INST STATUS BIG_ENDIAN\n  APPEND_ITEM VALUE 8 UINT\n  APPEND_ITEM value 16 UINT\n",
  "missing_packet_arguments" => "TELEMETRY INST\n",
  "unterminated_item_quote" => "TELEMETRY INST STATUS BIG_ENDIAN\n  APPEND_ITEM BAD 8 UINT \"unfinished\n  APPEND_ITEM GOOD 8 UINT\n",
  "unknown_override_packet" => "SELECT_TELEMETRY INST MISSING\n  DESCRIPTION text\n"
}

output = cases.map do |name, source|
  result = nil
  packet = nil
  Tempfile.create(["packet-diagnostic", ".txt"]) do |file|
    file.write(source)
    file.flush
    begin
      config = Cosmos::PacketConfig.new
      config.process_file(file.path, "INST")
      if name.start_with?("duplicate_")
        telemetry = config.telemetry.fetch("INST").fetch("STATUS")
        packet = {
          "length_bits" => telemetry.defined_length_bits,
          "items" => telemetry.sorted_items.reject { |item| item.bit_size == 0 }.map { |item|
            { "name" => item.name, "bit_offset" => item.bit_offset, "bit_size" => item.bit_size,
              "description" => item.description, "units" => item.units, "units_full" => item.units_full }
          }
        }
      end
    rescue StandardError => exception
      result = {
        "class" => exception.class.name,
        "message" => exception.message.lines.first.to_s.strip,
        "line" => exception.respond_to?(:line_number) ? exception.line_number : nil
      }
    end
  end
  { "name" => name, "source" => source, "error" => result, "packet" => packet }
end
puts JSON.generate(output)

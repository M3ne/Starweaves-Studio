#!/usr/bin/env ruby

require "json"

fixture = ARGV.fetch(0)
raise "Unknown fixture: #{fixture}" unless %w[demo install].include?(fixture)

root = ENV.fetch("COSMOS_ROOT", "/cosmos")
ENV["COSMOS_USERPATH"] = File.join(root, fixture)
ENV["COSMOS_NO_SIMPLECOV"] = "1"
$LOAD_PATH.unshift(File.join(root, "lib"))
require "cosmos"

_, error = Cosmos::System.load_configuration
raise error if error

def snapshot_default(value)
  case value
  when String
    { "bytes_hex" => value.unpack1("H*") }
  when Array
    value.map { |element| snapshot_default(element) }
  else
    value
  end
end

packets = []
{ "COMMAND" => Cosmos::System.commands, "TELEMETRY" => Cosmos::System.telemetry }.each do |kind, collection|
  collection.target_names.sort.each do |target|
    collection.packets(target).sort.each do |name, packet|
      packets << {
        "target" => target,
        "name" => name,
        "kind" => kind,
        "description" => packet.description,
        "byte_order" => packet.default_endianness.to_s,
        "length_bits" => packet.defined_length_bits,
        "items" => packet.sorted_items.map do |item|
          {
            "name" => item.name,
            "description" => item.description,
            "bit_offset" => item.bit_offset,
            "bit_size" => item.bit_size,
            "data_type" => item.data_type.to_s,
            "array_size" => item.array_size,
            "id_value" => item.id_value,
            "required" => item.required,
            "default" => snapshot_default(item.default),
            "minimum" => item.range && item.range.first,
            "maximum" => item.range && item.range.last,
            "states" => item.states,
            "units" => item.units,
            "units_full" => item.units_full,
            "format_string" => item.format_string
          }
        end
      }
    end
  end
end

puts JSON.generate("fixture" => fixture, "packets" => packets)

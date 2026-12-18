#!/usr/bin/env ruby

require "json"

root = ENV.fetch("COSMOS_ROOT", "/cosmos")
ENV["COSMOS_USERPATH"] = File.join(root, "install")
ENV["COSMOS_NO_SIMPLECOV"] = "1"
$LOAD_PATH.unshift(File.join(root, "lib"))
require "cosmos"

_, error = Cosmos::System.load_configuration
raise error if error

path = File.join(ENV.fetch("PHASE0_ROOT", "/phase0"), "xtce-command-array.xtce")
config = Cosmos::PacketConfig.new
config.process_file(path, "INST")
packets = config.commands.fetch("INST")
puts JSON.generate(
  "packets" => packets.values.map { |packet|
    {
      "name" => packet.packet_name,
      "length_bits" => packet.defined_length_bits,
      "items" => packet.sorted_items.map { |item|
        {
          "name" => item.name,
          "bit_offset" => item.bit_offset,
          "bit_size" => item.bit_size,
          "data_type" => item.data_type.to_s,
          "array_size" => item.array_size,
          "default" => item.default,
          "id_value" => item.id_value,
          "minimum" => item.range.min,
          "maximum" => item.range.max
        }
      }
    }
  }
)

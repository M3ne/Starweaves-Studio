#!/usr/bin/env ruby

require "json"

root = ENV.fetch("COSMOS_ROOT", "/cosmos")
ENV["COSMOS_USERPATH"] = File.join(root, "install")
ENV["COSMOS_NO_SIMPLECOV"] = "1"
$LOAD_PATH.unshift(File.join(root, "lib"))
require "cosmos"

_, error = Cosmos::System.load_configuration
raise error if error

path = File.join(ENV.fetch("PHASE0_ROOT", "/phase0"), "xtce-command.xtce")
config = Cosmos::PacketConfig.new
config.process_file(path, "INST")
packet = config.commands.fetch("INST").fetch("SET")
puts JSON.generate(
  "target" => packet.target_name,
  "name" => packet.packet_name,
  "description" => packet.description,
  "length_bits" => packet.defined_length_bits,
  "items" => packet.sorted_items.map { |item|
    {
      "name" => item.name,
      "bit_offset" => item.bit_offset,
      "bit_size" => item.bit_size,
      "data_type" => item.data_type.to_s,
      "description" => item.description,
      "minimum" => item.range.min,
      "maximum" => item.range.max,
      "default" => item.default
    }
  }
)

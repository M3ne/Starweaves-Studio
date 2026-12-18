#!/usr/bin/env ruby

require "json"

root = ENV.fetch("COSMOS_ROOT", "/cosmos")
ENV["COSMOS_USERPATH"] = File.join(root, "install")
ENV["COSMOS_NO_SIMPLECOV"] = "1"
$LOAD_PATH.unshift(File.join(root, "lib"))
require "cosmos"

_, error = Cosmos::System.load_configuration
raise error if error

path = File.join(ENV.fetch("PHASE0_ROOT", "/phase0"), "xtce-strings.xtce")
config = Cosmos::PacketConfig.new
config.process_file(path, "INST")
packets = [config.telemetry.fetch("INST").fetch("STATUS"), config.commands.fetch("INST").fetch("SET")]
puts JSON.generate(
  "packets" => packets.map { |packet|
    {
      "name" => packet.packet_name,
      "length_bits" => packet.defined_length_bits,
      "items" => packet.sorted_items.reject { |item| item.data_type == :DERIVED }.map { |item|
        { "name" => item.name, "data_type" => item.data_type.to_s,
          "bit_offset" => item.bit_offset, "bit_size" => item.bit_size,
          "default_bytes" => item.default && item.default.bytes }
      }
    }
  }
)

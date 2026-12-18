#!/usr/bin/env ruby

require "json"

root = ENV.fetch("COSMOS_ROOT", "/cosmos")
ENV["COSMOS_USERPATH"] = File.join(root, "install")
ENV["COSMOS_NO_SIMPLECOV"] = "1"
$LOAD_PATH.unshift(File.join(root, "lib"))
require "cosmos"

_, error = Cosmos::System.load_configuration
raise error if error

path = File.join(ENV.fetch("PHASE0_ROOT", "/phase0"), "xtce-byte-order.xtce")
config = Cosmos::PacketConfig.new
config.process_file(path, "INST")
packets = { "telemetry" => config.telemetry.fetch("INST"), "command" => config.commands.fetch("INST") }
puts JSON.generate(
  packets.transform_values { |group|
    group.values.map { |packet|
      {
        "name" => packet.packet_name,
        "byte_order" => packet.default_endianness.to_s,
        "items" => packet.sorted_items.reject { |item| item.data_type == :DERIVED }.map { |item|
          { "name" => item.name, "byte_order" => item.endianness.to_s }
        }
      }
    }
  }
)

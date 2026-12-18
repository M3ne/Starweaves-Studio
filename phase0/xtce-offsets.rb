#!/usr/bin/env ruby

require "json"

root = ENV.fetch("COSMOS_ROOT", "/cosmos")
ENV["COSMOS_USERPATH"] = File.join(root, "install")
ENV["COSMOS_NO_SIMPLECOV"] = "1"
$LOAD_PATH.unshift(File.join(root, "lib"))
require "cosmos"

_, error = Cosmos::System.load_configuration
raise error if error

path = File.join(ENV.fetch("PHASE0_ROOT", "/phase0"), "xtce-offsets.xtce")
config = Cosmos::PacketConfig.new
config.process_file(path, "INST")
packet = config.telemetry.fetch("INST").fetch("STATUS")
puts JSON.generate(
  "length_bits" => packet.defined_length_bits,
  "items" => packet.sorted_items.reject { |item| item.data_type == :DERIVED }.map { |item|
    { "name" => item.name, "bit_offset" => item.bit_offset, "bit_size" => item.bit_size }
  }.sort_by { |item| item["name"] }
)

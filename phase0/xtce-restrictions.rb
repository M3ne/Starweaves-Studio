#!/usr/bin/env ruby

require "json"

root = ENV.fetch("COSMOS_ROOT", "/cosmos")
ENV["COSMOS_USERPATH"] = File.join(root, "install")
ENV["COSMOS_NO_SIMPLECOV"] = "1"
$LOAD_PATH.unshift(File.join(root, "lib"))
require "cosmos"

_, error = Cosmos::System.load_configuration
raise error if error

path = File.join(ENV.fetch("PHASE0_ROOT", "/phase0"), "xtce-restrictions.xtce")
config = Cosmos::PacketConfig.new
config.process_file(path, "INST")
telemetry = config.telemetry.fetch("INST").fetch("STATUS").get_item("PKTID")
command = config.commands.fetch("INST").fetch("SET").get_item("OP")
puts JSON.generate(
  "telemetry" => { "id_value" => telemetry.id_value, "bit_offset" => telemetry.bit_offset },
  "command" => { "id_value" => command.id_value, "default" => command.default, "bit_offset" => command.bit_offset }
)

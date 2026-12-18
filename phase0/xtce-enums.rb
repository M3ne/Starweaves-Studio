#!/usr/bin/env ruby

require "json"

root = ENV.fetch("COSMOS_ROOT", "/cosmos")
ENV["COSMOS_USERPATH"] = File.join(root, "install")
ENV["COSMOS_NO_SIMPLECOV"] = "1"
$LOAD_PATH.unshift(File.join(root, "lib"))
require "cosmos"

_, error = Cosmos::System.load_configuration
raise error if error

path = File.join(ENV.fetch("PHASE0_ROOT", "/phase0"), "xtce-enums.xtce")
config = Cosmos::PacketConfig.new
config.process_file(path, "INST")
telemetry = config.telemetry.fetch("INST").fetch("STATUS").get_item("MODE")
commands = config.commands.fetch("INST")
puts JSON.generate(
  "telemetry" => {
    "states" => telemetry.states,
    "units" => telemetry.units,
    "units_full" => telemetry.units_full,
    "description" => telemetry.description
  },
  "commands" => commands.values.map { |packet|
    item = packet.get_item("MODE")
    { "name" => packet.packet_name, "states" => item.states,
      "default" => item.default, "id_value" => item.id_value }
  }
)

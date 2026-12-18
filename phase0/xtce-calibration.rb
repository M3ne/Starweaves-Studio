#!/usr/bin/env ruby

require "json"

root = ENV.fetch("COSMOS_ROOT", "/cosmos")
ENV["COSMOS_USERPATH"] = File.join(root, "install")
ENV["COSMOS_NO_SIMPLECOV"] = "1"
$LOAD_PATH.unshift(File.join(root, "lib"))
require "cosmos"

_, error = Cosmos::System.load_configuration
raise error if error

path = File.join(ENV.fetch("PHASE0_ROOT", "/phase0"), "xtce-calibration.xtce")
config = Cosmos::PacketConfig.new
config.process_file(path, "INST")
telemetry = config.telemetry.fetch("INST").fetch("STATUS").get_item("TEMP")
command = config.commands.fetch("INST").fetch("SET").get_item("LEVEL")
puts JSON.generate(
  "telemetry" => {
    "coefficients" => telemetry.read_conversion.coeffs,
    "limits" => telemetry.limits.values.fetch(:DEFAULT),
    "enabled" => telemetry.limits.enabled,
    "persistence" => telemetry.limits.persistence_setting
  },
  "command" => { "coefficients" => command.write_conversion.coeffs }
)

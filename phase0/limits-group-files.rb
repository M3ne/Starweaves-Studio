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

sources = [
  "TELEMETRY INST STATUS BIG_ENDIAN\n  APPEND_ITEM VALUE 8 UINT\nLIMITS_GROUP mixed\n  LIMITS_GROUP_ITEM INST STATUS VALUE\n",
  "LIMITS_GROUP_ITEM INST STATUS VALUE\nLIMITS_GROUP MIXED\n  LIMITS_GROUP_ITEM INST STATUS VALUE\n"
]
config = Cosmos::PacketConfig.new
sources.each do |source|
  Tempfile.create(["limits-group-file", ".txt"]) do |file|
    file.write(source)
    file.flush
    config.process_file(file.path, "INST")
  end
end
puts JSON.generate("sources" => sources, "groups" => config.limits_groups)

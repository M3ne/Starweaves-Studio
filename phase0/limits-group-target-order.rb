#!/usr/bin/env ruby

require "json"
require "tmpdir"
require "fileutils"

Dir.mktmpdir("target-order") do |dir|
  targets = File.join(dir, "config", "targets")
  %w[ZETA ALPHA].each do |target|
    directory = File.join(targets, target, "cmd_tlm")
    FileUtils.mkdir_p(directory)
    File.write(File.join(targets, target, "target.txt"), "TELEMETRY packets.txt\n")
    File.write(File.join(directory, "packets.txt"), <<~CONFIG)
      TELEMETRY <%= @target_name %> STATUS BIG_ENDIAN
        APPEND_ITEM VALUE 8 UINT
      LIMITS_GROUP SHARED
        LIMITS_GROUP_ITEM <%= @target_name %> STATUS VALUE
    CONFIG
  end
  FileUtils.mkdir_p(File.join(targets, "SYSTEM"))
  system = File.join(dir, "config", "system", "system.txt")
  FileUtils.mkdir_p(File.dirname(system))
  File.write(system, "DECLARE_TARGET ZETA\nDECLARE_TARGET ALPHA\n")

  ENV["COSMOS_USERPATH"] = dir
  ENV["COSMOS_NO_SIMPLECOV"] = "1"
  $LOAD_PATH.unshift(File.join(ENV.fetch("COSMOS_ROOT", "/cosmos"), "lib"))
  require "cosmos"

  cases = {}
  {
    "explicit" => "DECLARE_TARGET ZETA\nDECLARE_TARGET ALPHA\n",
    "automatic" => "AUTO_DECLARE_TARGETS\nDECLARE_TARGET ZETA\n",
    "alias" => "DECLARE_TARGET ZETA ALIAS\nDECLARE_TARGET ALPHA\n",
    "alias_before_auto" => "DECLARE_TARGET ZETA ALIAS\nAUTO_DECLARE_TARGETS\n",
    "auto_before_alias" => "AUTO_DECLARE_TARGETS\nDECLARE_TARGET ZETA ALIAS\n",
    "nil_alias" => "DECLARE_TARGET ZETA nil\nDECLARE_TARGET ALPHA NULL\n"
  }.each do |name, source|
    File.write(system, source)
    Cosmos::System.instance.process_file(system)
    config = Cosmos::PacketConfig.new
    Cosmos::System.targets.each_value do |target|
      target.cmd_tlm_files.each { |file| config.process_file(file, target.name) }
    end
    cases[name] = { "targets" => Cosmos::System.targets.keys, "groups" => config.limits_groups }
  end
  puts JSON.generate(cases)
end

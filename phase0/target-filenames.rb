#!/usr/bin/env ruby

require "json"
require "tmpdir"
require "fileutils"
require "pathname"

files = {
  "targets/INST/target.txt" => "TELEMETRY default.txt\n",
  "targets/INST/alternate.txt" => "TELEMETRY alternate.txt\n",
  "targets/INST/config/nested.txt" => "COMMANDS commands.txt\n",
  "targets/INST/config/with spaces.txt" => "TELEMETRY alternate.txt\n",
  "targets/INST/bad.txt" => "  UNKNOWN_FIELD value\n",
  "targets/INST/cmd_tlm/default.txt" => "TELEMETRY <%= @target_name %> DEFAULT BIG_ENDIAN\n  APPEND_ITEM VALUE 8 UINT\n",
  "targets/INST/cmd_tlm/alternate.txt" => "TELEMETRY <%= @target_name %> ALTERNATE BIG_ENDIAN\n  APPEND_ITEM VALUE 8 UINT\n",
  "targets/INST/cmd_tlm/commands.txt" => "COMMAND <%= @target_name %> SEND BIG_ENDIAN\n  APPEND_PARAMETER VALUE 8 UINT 0 255 0\n",
  "targets/ONLY/custom.txt" => "TELEMETRY one.txt\n",
  "targets/ONLY/cmd_tlm/one.txt" => "TELEMETRY ONLY ONE BIG_ENDIAN\n  APPEND_ITEM VALUE 8 UINT\n",
  "targets/SYSTEM/cmd_tlm/meta.txt" => "TELEMETRY SYSTEM META BIG_ENDIAN\n  APPEND_ID_ITEM PKTID 8 UINT 1\n  APPEND_ITEM CONFIG 256 STRING\n  APPEND_ITEM COSMOS_VERSION 240 STRING\n  APPEND_ITEM USER_VERSION 240 STRING\n  APPEND_ITEM RUBY_VERSION 240 STRING\n"
}
cases = {
  "default" => "DECLARE_TARGET INST\n",
  "alternate" => "DECLARE_TARGET INST nil alternate.txt\n",
  "nested_alias" => "DECLARE_TARGET INST OTHER config/nested.txt\n",
  "distinct_aliases" => "DECLARE_TARGET INST nil alternate.txt\nDECLARE_TARGET INST OTHER config/nested.txt\n",
  "quoted_filename" => "DECLARE_TARGET INST OTHER \"config/with spaces.txt\"\n",
  "custom_without_default" => "DECLARE_TARGET ONLY nil custom.txt\n",
  "replace_target" => "DECLARE_TARGET INST\nDECLARE_TARGET INST nil alternate.txt\n",
  "replace_alias_source" => "DECLARE_TARGET INST SHARED alternate.txt\nDECLARE_TARGET ONLY SHARED custom.txt\n",
  "automatic_after_custom" => "DECLARE_TARGET INST nil alternate.txt\nAUTO_DECLARE_TARGETS\n",
  "null_filename" => "DECLARE_TARGET INST nil NULL\n",
  "missing_custom" => "DECLARE_TARGET INST OTHER missing.txt\n",
  "invalid_custom" => "DECLARE_TARGET INST OTHER bad.txt\n",
  "missing_default" => "DECLARE_TARGET EMPTY nil nil\n"
}

Dir.mktmpdir("target-filenames") do |dir|
  config_root = File.join(dir, "config")
  files.each do |path, source|
    destination = File.join(config_root, path)
    FileUtils.mkdir_p(File.dirname(destination))
    File.write(destination, source)
  end
  %w[SYSTEM EMPTY].each { |name| FileUtils.mkdir_p(File.join(config_root, "targets", name)) }
  system = File.join(config_root, "system", "system.txt")
  FileUtils.mkdir_p(File.dirname(system))
  File.write(system, cases.fetch("default"))
  ENV["COSMOS_USERPATH"] = dir
  ENV["COSMOS_NO_SIMPLECOV"] = "1"
  $LOAD_PATH.unshift(File.join(ENV.fetch("COSMOS_ROOT", "/cosmos"), "lib"))
  require "cosmos"

  output = cases.map do |name, source|
    File.write(system, source)
    begin
      Cosmos::System.instance.process_file(system)
      targets = Cosmos::System.targets.map do |target_name, target|
        next if target_name == "SYSTEM"
        packet_config = Cosmos::PacketConfig.new
        target.cmd_tlm_files.each { |file| packet_config.process_file(file, target_name) }
        packets = {
          "telemetry" => (packet_config.telemetry[target_name] || {}).keys.sort,
          "command" => (packet_config.commands[target_name] || {}).keys.sort
        }
        filename = File.file?(target.filename) ? Pathname.new(target.filename).relative_path_from(Pathname.new(target.dir)).to_s : nil
        { "name" => target_name, "filename" => filename, "packets" => packets }
      end.compact
      { "name" => name, "system" => source, "targets" => targets, "error" => nil }
    rescue StandardError => exception
      { "name" => name, "system" => source, "targets" => nil,
        "error" => { "class" => exception.class.name, "message" => exception.message.lines.first.to_s.strip } }
    end
  end
  puts JSON.generate("files" => files, "cases" => output)
end

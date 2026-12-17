#!/usr/bin/env ruby

require "fileutils"
require "json"

COSMOS_ROOT = ENV.fetch("COSMOS_ROOT", "/cosmos")
OUTPUT = ENV.fetch("INVENTORY_OUTPUT", "/output/inventory")

FileUtils.mkdir_p(OUTPUT)

def write_json(name, value)
  File.write(File.join(OUTPUT, "#{name}.json"), JSON.pretty_generate(value) + "\n")
end

def relative(path)
  path.delete_prefix("#{COSMOS_ROOT}/")
end

def config_keywords
  keywords = {}
  Dir.glob(File.join(COSMOS_ROOT, "lib/cosmos/**/*.rb")).sort.each do |path|
    lines = File.readlines(path)
    lines.each_with_index do |line, index|
      next unless line =~ /^\s*when\s+/

      line.scan(/['"]([A-Z][A-Z0-9_]*)['"]/).flatten.each do |keyword|
        form = lines[index..[index + 12, lines.length - 1].min]
          .find { |candidate| candidate.include?("verify_num_parameters") || candidate.include?("verify_min_parameters") }
          &.strip
        entry = {
          "file" => relative(path),
          "line" => index + 1,
          "accepted_form" => form
        }
        keywords[keyword] ||= []
        keywords[keyword] << entry unless keywords[keyword].include?(entry)
      end
    end
  end

  keywords.sort.map do |keyword, sources|
    {
      "keyword" => keyword,
      "sources" => sources
    }
  end
end

def server_api_methods
  path = File.join(COSMOS_ROOT, "lib/cosmos/tools/cmd_tlm_server/api.rb")
  lines = File.readlines(path)
  whitelist = lines.join.scan(/['"]([a-z_!?=]+)['"]/).flatten
  methods = []

  lines.each_with_index do |line, index|
    next unless line =~ /^\s*def\s+([a-zA-Z0-9_!?=]+)(.*)/

    name = Regexp.last_match(1)
    signature = line.strip
    methods << {
      "name" => name,
      "signature" => signature,
      "line" => index + 1,
      "whitelisted" => whitelist.include?(name)
    }
  end

  methods
end

def source_counts
  lib = Dir.glob(File.join(COSMOS_ROOT, "lib/cosmos/**/*.rb")).length
  spec = Dir.glob(File.join(COSMOS_ROOT, "spec/**/*.rb")).length
  test = Dir.glob(File.join(COSMOS_ROOT, "test/**/*.rb")).length
  subsystems = {}

  Dir.glob(File.join(COSMOS_ROOT, "lib/cosmos/*")).select { |path| File.directory?(path) }.sort.each do |path|
    subsystems[File.basename(path)] = Dir.glob(File.join(path, "**/*.rb")).length
  end

  {
    "ruby_source_files" => lib,
    "spec_files" => spec,
    "test_files" => test,
    "subsystems" => subsystems
  }
end

def interface_protocols
  paths = [
    File.join(COSMOS_ROOT, "lib/cosmos/interfaces/**/*.rb"),
    File.join(COSMOS_ROOT, "lib/cosmos/streams/**/*.rb")
  ]
  Dir.glob(paths).sort.map do |path|
    text = File.read(path)
    class_name = text[/^\s*class\s+([A-Za-z0-9_:]+)/, 1]
    {
      "class" => class_name,
      "file" => relative(path)
    }
  end
end

write_json("config_keywords", config_keywords)
write_json("server_api_methods", server_api_methods)
write_json("source_counts", source_counts)
write_json("interface_protocols", interface_protocols)

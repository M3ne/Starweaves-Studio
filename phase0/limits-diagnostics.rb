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

prefix = "TELEMETRY INST STATUS BIG_ENDIAN\n  APPEND_ITEM VALUE 8 UINT\n"
cases = {
  "valid_boundaries" => prefix + "    LIMITS DEFAULT 1 ENABLED 0 0 10 10 0 10\n",
  "negative_persistence" => prefix + "    LIMITS DEFAULT -1 ENABLED 0 1 4 5\n",
  "hex_persistence" => prefix + "    LIMITS DEFAULT 0x2 ENABLED 0 1 4 5\n",
  "plus_hex_persistence" => prefix + "    LIMITS DEFAULT +0x2 ENABLED 0 1 4 5\n",
  "binary_persistence" => prefix + "    LIMITS DEFAULT 0b10 ENABLED 0 1 4 5\n",
  "octal_persistence" => prefix + "    LIMITS DEFAULT 010 ENABLED 0 1 4 5\n",
  "underscored_persistence" => prefix + "    LIMITS DEFAULT 1_000 ENABLED 0 1 4 5\n",
  "invalid_octal_persistence" => prefix + "    LIMITS DEFAULT 08 ENABLED 0 1 4 5\n",
  "invalid_underscored_persistence" => prefix + "    LIMITS DEFAULT 1__0 ENABLED 0 1 4 5\n",
  "nondefault_first" => prefix + "    LIMITS TVAC 1 ENABLED 0 1 4 5\n",
  "bad_red_low" => prefix + "    LIMITS DEFAULT 1 ENABLED 2 1 4 5\n",
  "equal_yellow" => prefix + "    LIMITS DEFAULT 1 ENABLED 0 1 1 5\n",
  "bad_red_high" => prefix + "    LIMITS DEFAULT 1 ENABLED 0 1 4 3\n",
  "green_outside" => prefix + "    LIMITS DEFAULT 1 ENABLED 0 1 4 5 0 3\n",
  "equal_green" => prefix + "    LIMITS DEFAULT 1 ENABLED 0 1 4 5 2 2\n",
  "one_green" => prefix + "    LIMITS DEFAULT 1 ENABLED 0 1 4 5 2\n",
  "invalid_number" => prefix + "    LIMITS DEFAULT 1 ENABLED 0 BAD 4 5\n",
  "bad_enabled" => prefix + "    LIMITS DEFAULT 1 MAYBE 0 1 4 5\n",
  "bad_persistence" => prefix + "    LIMITS DEFAULT BAD ENABLED 0 1 4 5\n",
  "state_before_limits" => prefix + "    STATE OFF 0\n    LIMITS DEFAULT 1 ENABLED 0 1 4 5\n",
  "limits_before_state" => prefix + "    LIMITS DEFAULT 1 ENABLED 0 1 4 5\n    STATE OFF 0\n",
  "command_limits" => "COMMAND INST SET BIG_ENDIAN\n  APPEND_PARAMETER VALUE 8 UINT 0 255 0\n    LIMITS DEFAULT 1 ENABLED 0 1 4 5\n"
}

output = cases.map do |name, source|
  Tempfile.create(["limits-diagnostic", ".txt"]) do |file|
    file.write(source)
    file.flush
    begin
      config = Cosmos::PacketConfig.new
      config.process_file(file.path, "INST")
      item = config.telemetry.fetch("INST").fetch("STATUS").get_item("VALUE")
      { "name" => name, "source" => source, "error" => nil,
        "limits" => { "values" => item.limits.values, "enabled" => item.limits.enabled,
                      "persistence" => item.limits.persistence_setting } }
    rescue StandardError => exception
      { "name" => name, "source" => source,
        "error" => { "class" => exception.class.name, "message" => exception.message.lines.first.to_s.strip,
                     "line" => exception.respond_to?(:line_number) ? exception.line_number : nil },
        "limits" => nil }
    end
  end
end
puts JSON.generate(output)

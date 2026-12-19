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
  "decimal_thresholds" => prefix + "    LIMITS DEFAULT 1 ENABLED -1_000.0 -1_0.5 1_0.5 1_000.0\n",
  "exponent_thresholds" => prefix + "    LIMITS DEFAULT 1 ENABLED 0 1e1_0 2e1_0 3e1_0\n",
  "quoted_thresholds" => prefix + "    LIMITS DEFAULT 1 ENABLED \" -1_0 \" 0 1 2\n",
  "threshold_double_underscore" => prefix + "    LIMITS DEFAULT 1 ENABLED 0 1__0 20 30\n",
  "threshold_trailing_underscore" => prefix + "    LIMITS DEFAULT 1 ENABLED 0 1_ 2 3\n",
  "threshold_exponent_underscore" => prefix + "    LIMITS DEFAULT 1 ENABLED 0 1e_2 200 300\n",
  "threshold_underscore_before_decimal" => prefix + "    LIMITS DEFAULT 1 ENABLED 0 1_.0 2 3\n",
  "threshold_underscore_after_decimal" => prefix + "    LIMITS DEFAULT 1 ENABLED 0 1._0 2 3\n",
  "threshold_trailing_decimal" => prefix + "    LIMITS DEFAULT 1 ENABLED 0 1. 2 3\n",
  "threshold_decimal_exponent" => prefix + "    LIMITS DEFAULT 1 ENABLED 0 1.e0 2 3\n",
  "threshold_numeric_order" => prefix + "    LIMITS DEFAULT 1 ENABLED 1_0 9 20 30\n",
  "green_numeric_order" => prefix + "    LIMITS DEFAULT 1 ENABLED 0 1_0 3_0 40 9 20\n",
  "hex_integer_thresholds" => prefix + "    LIMITS DEFAULT 1 ENABLED -0x10 -0X1 +0x1 0X10\n",
  "hex_fraction_thresholds" => prefix + "    LIMITS DEFAULT 1 ENABLED -0x1.fp2 -0x1p+2 0x1.8P1 0x1_0p1_0\n",
  "hex_integer_separator" => prefix + "    LIMITS DEFAULT 1 ENABLED 0 0x1_1.0p0 0x20 0x30\n",
  "hex_rounding_thresholds" => prefix + "    LIMITS DEFAULT 1 ENABLED 0 0x1.00000000000018p0 0x1.fffffffffffff8p0 3\n",
  "hex_subnormal_thresholds" => prefix + "    LIMITS DEFAULT 1 ENABLED -1 0x1p-1075 0x1p-1074 1\n",
  "hex_long_mantissa" => prefix + "    LIMITS DEFAULT 1 ENABLED 0 0x1.0000000000000000000000000000001p0 2 3\n",
  "hex_long_leading_zeroes" => prefix + "    LIMITS DEFAULT 1 ENABLED 0 0x0.000000000000000000000000000000000000000000000000000000000000001p0 1 2\n",
  "hex_max_finite" => prefix + "    LIMITS DEFAULT 1 ENABLED 0 1 2 0x1.fffffffffffffp1023\n",
  "decimal_max_finite" => prefix + "    LIMITS DEFAULT 1 ENABLED 0 1 2 1.7976931348623157e308\n",
  "hex_huge_underflow" => prefix + "    LIMITS DEFAULT 1 ENABLED -1 0x1p-999999999999999999 1 2\n",
  "hex_zero_large_exponent" => prefix + "    LIMITS DEFAULT 1 ENABLED -1 0x0p999999999999999999 1 2\n",
  "decimal_underflow" => prefix + "    LIMITS DEFAULT 1 ENABLED -1 1e-9999 1 2\n",
  "hex_fraction_without_exponent" => prefix + "    LIMITS DEFAULT 1 ENABLED 0 0x1.8 2 3\n",
  "hex_fraction_separator" => prefix + "    LIMITS DEFAULT 1 ENABLED 0 0x1.1_1p0 2 3\n",
  "hex_alphabetic_separator" => prefix + "    LIMITS DEFAULT 1 ENABLED 0 0xA_B 200 300\n",
  "hex_missing_integer" => prefix + "    LIMITS DEFAULT 1 ENABLED 0 0x.8p0 2 3\n",
  "hex_missing_fraction" => prefix + "    LIMITS DEFAULT 1 ENABLED 0 0x1.p0 2 3\n",
  "hex_missing_exponent" => prefix + "    LIMITS DEFAULT 1 ENABLED 0 0x1p 2 3\n",
  "hex_bad_exponent" => prefix + "    LIMITS DEFAULT 1 ENABLED 0 0x1p1__0 2000 3000\n",
  "hex_zero_multiple_points" => prefix + "    LIMITS DEFAULT 1 ENABLED 0 0x0.0.0p0 2 3\n",
  "hex_zero_bad_exponent" => prefix + "    LIMITS DEFAULT 1 ENABLED 0 0x0p--1 2 3\n",
  "hex_order" => prefix + "    LIMITS DEFAULT 1 ENABLED 0x10 0x1p2 0x20 0x30\n",
  "hex_green_order" => prefix + "    LIMITS DEFAULT 1 ENABLED 0 0x1p2 0x10 32 0x1p1 8\n",
  "hex_overflow" => prefix + "    LIMITS DEFAULT 1 ENABLED 0 1 2 0x1p1024\n",
  "decimal_overflow" => prefix + "    LIMITS DEFAULT 1 ENABLED 0 1 2 1e9999\n",
  "persistence_max" => prefix + "    LIMITS DEFAULT 170141183460469231731687303715884105727 ENABLED 0 1 2 3\n",
  "persistence_min" => prefix + "    LIMITS DEFAULT -170141183460469231731687303715884105728 ENABLED 0 1 2 3\n",
  "persistence_above_max" => prefix + "    LIMITS DEFAULT 170141183460469231731687303715884105728 ENABLED 0 1 2 3\n",
  "persistence_below_min" => prefix + "    LIMITS DEFAULT -170141183460469231731687303715884105729 ENABLED 0 1 2 3\n",
  "persistence_hex_overflow" => prefix + "    LIMITS DEFAULT 0x80000000000000000000000000000000 ENABLED 0 1 2 3\n",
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
        "limits" => { "values" => item.limits.values.transform_values { |values| values.map { |value| value.finite? ? value : value.to_s } },
                      "enabled" => item.limits.enabled,
                      "persistence" => item.limits.persistence_setting.to_s } }
    rescue StandardError => exception
      { "name" => name, "source" => source,
        "error" => { "class" => exception.class.name, "message" => exception.message.lines.first.to_s.strip,
                     "line" => exception.respond_to?(:line_number) ? exception.line_number : nil },
        "limits" => nil }
    end
  end
end
puts JSON.generate(output)

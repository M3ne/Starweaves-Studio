#!/usr/bin/env ruby

require "json"
require "shellwords"

fixture = ARGV.fetch(0)
raise "Unknown fixture: #{fixture}" unless %w[demo install].include?(fixture)

root = ENV.fetch("COSMOS_ROOT", "/cosmos")
ENV["COSMOS_USERPATH"] = File.join(root, fixture)
ENV["COSMOS_NO_SIMPLECOV"] = "1"
$LOAD_PATH.unshift(File.join(root, "lib"))
require "cosmos"

_, error = Cosmos::System.load_configuration
raise error if error

def snapshot_default(value)
  case value
  when String
    { "bytes_hex" => value.unpack1("H*") }
  when Array
    value.map { |element| snapshot_default(element) }
  else
    value
  end
end

def snapshot_conversion(conversion, direction)
  return nil unless conversion

  case conversion
  when Cosmos::PolynomialConversion
    { "kind" => "polynomial", "coefficients" => conversion.coeffs }
  when Cosmos::SegmentedPolynomialConversion
    segments = conversion.instance_variable_get(:@segments)
    { "kind" => "segmented", "segments" => segments.map { |s|
      { "lower_bound" => s.lower_bound, "coefficients" => s.coeffs }
    } }
  when Cosmos::GenericConversion
    { "kind" => "generic", "body" => conversion.code_to_eval,
      "converted_type" => conversion.converted_type && conversion.converted_type.to_s,
      "converted_bit_size" => conversion.converted_bit_size }
  else
    config = Shellwords.split(conversion.to_config(direction))
    raise "Unexpected conversion config: #{config.inspect}" unless config[0] == "#{direction}_CONVERSION" && config[1]
    { "kind" => "named", "class" => conversion.class.name.split("::").last,
      "arguments" => config[2..-1] }
  end
end

def snapshot_conversions(item)
  { "read" => snapshot_conversion(item.read_conversion, "READ"),
    "write" => snapshot_conversion(item.write_conversion, "WRITE") }
end

def snapshot_limits(item)
  limits = item.limits
  return nil unless limits && limits.values

  { "sets" => limits.values, "enabled" => limits.enabled,
    "persistence" => limits.persistence_setting }
end

def snapshot_limits_response(item)
  response = item.limits && item.limits.response
  return nil unless response

  config = Shellwords.split(response.to_config)
  raise "Unexpected limits response config: #{config.inspect}" unless config[0] == "LIMITS_RESPONSE" && config[1]
  { "class" => response.class.name.split("::").last, "arguments" => config[2..-1] }
end

class Phase0LimitsResponse < Cosmos::LimitsResponse
  def initialize(*arguments)
    @arguments = arguments
  end

  def to_config
    "LIMITS_RESPONSE phase0_limits_response.rb #{@arguments.map { |arg| Shellwords.escape(arg) }.join(' ')}"
  end
end

class Phase0DefaultLimitsResponse < Cosmos::LimitsResponse
end

class AuditProcessor < Cosmos::Processor
  def initialize(*arguments)
    super(:CONVERTED)
    @arguments = arguments
  end

  def to_config
    "PROCESSOR #{@name} audit_processor.rb #{@arguments.map { |arg| Shellwords.escape(arg) }.join(' ')}"
  end
end

class Phase0CustomConversion < Cosmos::Conversion
  def initialize(*arguments)
    super()
    @arguments = arguments
  end

  def to_config(read_or_write)
    "#{read_or_write}_CONVERSION phase0_custom_conversion.rb #{@arguments.map { |arg| Shellwords.escape(arg) }.join(' ')}"
  end
end

def snapshot_processors(packet)
  packet.processors.values.map do |processor|
    config = Shellwords.split(processor.to_config)
    raise "Unexpected processor config: #{config.inspect}" unless config[0] == "PROCESSOR" && config[1] && config[2]
    { "name" => processor.name, "class" => processor.class.name.split("::").last,
      "arguments" => config[3..-1] }
  end.sort_by { |processor| processor["name"] }
end

cases = Cosmos::PacketConfig.new
cases.process_file(File.join(__dir__, "conversions.txt"), "INST")
conversion_cases = cases.telemetry.fetch("INST").fetch("CONVERSIONS").sorted_items.reject { |item| item.bit_size == 0 }.map do |item|
  { "name" => item.name, "conversions" => snapshot_conversions(item) }
end

limit_cases = Cosmos::PacketConfig.new
limit_cases.process_file(File.join(__dir__, "limits-processors.txt"), "INST")
limit_packet = limit_cases.telemetry.fetch("INST").fetch("LIMITS_PROCESSORS")
limits_processor_cases = {
  "items" => limit_packet.sorted_items.reject { |item| item.bit_size == 0 }.map { |item|
    { "name" => item.name, "limits" => snapshot_limits(item) }
  },
  "processors" => snapshot_processors(limit_packet)
}

response_cases = Cosmos::PacketConfig.new
response_cases.process_file(File.join(__dir__, "limits-responses.txt"), "INST")
limits_response_cases = response_cases.telemetry.fetch("INST").fetch("RESPONSES").sorted_items.reject { |item| item.bit_size == 0 }.map do |item|
  { "name" => item.name, "limits_response" => snapshot_limits_response(item) }
end

group_cases = Cosmos::PacketConfig.new
group_cases.process_file(File.join(__dir__, "limits-groups.txt"), "SYSTEM")

packets = []
{ "COMMAND" => Cosmos::System.commands, "TELEMETRY" => Cosmos::System.telemetry }.each do |kind, collection|
  collection.target_names.sort.each do |target|
    collection.packets(target).sort.each do |name, packet|
      packets << {
        "target" => target,
        "name" => name,
        "kind" => kind,
        "description" => packet.description,
        "byte_order" => packet.default_endianness.to_s,
        "length_bits" => packet.defined_length_bits,
        "allow_short" => packet.short_buffer_allowed,
        "hazardous" => packet.hazardous,
        "hazardous_description" => packet.hazardous_description,
        "disabled" => packet.disabled,
        "disable_messages" => packet.messages_disabled,
        "hidden" => packet.hidden,
        "metadata" => packet.meta,
        "processors" => snapshot_processors(packet),
        "items" => packet.sorted_items.map do |item|
          {
            "name" => item.name,
            "description" => item.description,
            "bit_offset" => item.bit_offset,
            "bit_size" => item.bit_size,
            "data_type" => item.data_type.to_s,
            "endianness" => item.endianness.to_s,
            "array_size" => item.array_size,
            "array_length" => item.array_size && item.array_size > 0 ? item.array_size / item.bit_size : nil,
            "id_value" => item.id_value,
            "required" => item.required,
            "overflow" => item.overflow.to_s,
            "overlap" => item.overlap,
            "default" => snapshot_default(item.default),
            "minimum" => item.range && item.range.first,
            "maximum" => item.range && item.range.last,
            "states" => item.states,
            "hazardous_states" => item.hazardous,
            "state_colors" => item.state_colors,
            "units" => item.units,
            "units_full" => item.units_full,
            "format_string" => item.format_string,
            "conversions" => snapshot_conversions(item),
            "limits" => snapshot_limits(item),
            "limits_response" => snapshot_limits_response(item),
            "metadata" => item.meta
          }
        end
      }
    end
  end
end

puts JSON.generate("fixture" => fixture, "packets" => packets, "conversion_cases" => conversion_cases,
                   "limits_processor_cases" => limits_processor_cases, "limits_response_cases" => limits_response_cases,
                   "limits_groups" => Cosmos::System.limits.groups, "limits_group_cases" => group_cases.limits_groups)

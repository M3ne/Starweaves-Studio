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

source = <<~CONFIG
  TELEMETRY INST STATUS BIG_ENDIAN
    APPEND_ITEM VALUE 8 UINT
      GENERIC_READ_CONVERSION_START UINT 8
        value + 1
      GENERIC_READ_CONVERSION_END
  SELECT_TELEMETRY INST STATUS
    SELECT_ITEM VALUE
      GENERIC_READ_CONVERSION_START FLOAT 64
        value * 2
      GENERIC_READ_CONVERSION_END
      GENERIC_WRITE_CONVERSION_START UINT 16
        value / 2
      GENERIC_WRITE_CONVERSION_END
CONFIG
Tempfile.create(["conversion-override", ".txt"]) do |file|
  file.write(source)
  file.flush
  config = Cosmos::PacketConfig.new
  config.process_file(file.path, "INST")
  item = config.telemetry.fetch("INST").fetch("STATUS").get_item("VALUE")
  snapshot = ->(conversion) {
    { "body" => conversion.code_to_eval, "type" => conversion.converted_type.to_s,
      "size" => conversion.converted_bit_size }
  }
  puts JSON.generate("source" => source, "read" => snapshot.call(item.read_conversion),
                     "write" => snapshot.call(item.write_conversion))
end

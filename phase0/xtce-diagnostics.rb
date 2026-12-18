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

cases = {
  "missing_parameter" => "<SpaceSystem name=\"INST\"><TelemetryMetaData><ContainerSet><SequenceContainer name=\"STATUS\"><EntryList>\n  <ParameterRefEntry parameterRef=\"MISSING\"/>\n</EntryList></SequenceContainer></ContainerSet></TelemetryMetaData></SpaceSystem>",
  "missing_parameter_type" => "<SpaceSystem name=\"INST\"><TelemetryMetaData><ParameterSet><Parameter name=\"VALUE\" parameterTypeRef=\"MISSING\"/></ParameterSet><ContainerSet><SequenceContainer name=\"STATUS\"><EntryList>\n  <ParameterRefEntry parameterRef=\"VALUE\"/>\n</EntryList></SequenceContainer></ContainerSet></TelemetryMetaData></SpaceSystem>",
  "missing_argument" => "<SpaceSystem name=\"INST\"><CommandMetaData><MetaCommandSet><MetaCommand name=\"SET\"><CommandContainer><EntryList>\n  <ArgumentRefEntry argumentRef=\"MISSING\"/>\n</EntryList></CommandContainer></MetaCommand></MetaCommandSet></CommandMetaData></SpaceSystem>",
  "missing_argument_type" => "<SpaceSystem name=\"INST\"><CommandMetaData><MetaCommandSet><MetaCommand name=\"SET\"><ArgumentList><Argument name=\"VALUE\" argumentTypeRef=\"MISSING\"/></ArgumentList><CommandContainer><EntryList>\n  <ArgumentRefEntry argumentRef=\"VALUE\"/>\n</EntryList></CommandContainer></MetaCommand></MetaCommandSet></CommandMetaData></SpaceSystem>",
  "missing_base" => "<SpaceSystem name=\"INST\"><TelemetryMetaData><ContainerSet><SequenceContainer name=\"STATUS\">\n  <BaseContainer containerRef=\"MISSING\"/>\n</SequenceContainer></ContainerSet></TelemetryMetaData></SpaceSystem>",
  "missing_base_command" => "<SpaceSystem name=\"INST\"><CommandMetaData><MetaCommandSet><MetaCommand name=\"SET\">\n  <BaseMetaCommand metaCommandRef=\"MISSING\"/>\n</MetaCommand></MetaCommandSet></CommandMetaData></SpaceSystem>",
  "missing_array_argument" => "<SpaceSystem name=\"INST\"><CommandMetaData><MetaCommandSet><MetaCommand name=\"SET\"><CommandContainer><EntryList>\n  <ArrayArgumentRefEntry parameterRef=\"MISSING\"/>\n</EntryList></CommandContainer></MetaCommand></MetaCommandSet></CommandMetaData></SpaceSystem>",
  "missing_array_argument_type" => "<SpaceSystem name=\"INST\"><CommandMetaData><ArgumentTypeSet><ArrayArgumentType name=\"ARRAY\" arrayTypeRef=\"MISSING\"/></ArgumentTypeSet><MetaCommandSet><MetaCommand name=\"SET\"><ArgumentList><Argument name=\"VALUE\" argumentTypeRef=\"ARRAY\"/></ArgumentList><CommandContainer><EntryList>\n  <ArrayArgumentRefEntry parameterRef=\"VALUE\"/>\n</EntryList></CommandContainer></MetaCommand></MetaCommandSet></CommandMetaData></SpaceSystem>",
  "invalid_polynomial_exponent" => "<SpaceSystem name=\"INST\"><TelemetryMetaData><ParameterTypeSet><IntegerParameterType name=\"T\"><IntegerDataEncoding><DefaultCalibrator><PolynomialCalibrator>\n  <Term exponent=\"bad\" coefficient=\"1\"/>\n</PolynomialCalibrator></DefaultCalibrator></IntegerDataEncoding></IntegerParameterType></ParameterTypeSet></TelemetryMetaData></SpaceSystem>",
  "invalid_polynomial_coefficient" => "<SpaceSystem name=\"INST\"><TelemetryMetaData><ParameterTypeSet><IntegerParameterType name=\"T\"><IntegerDataEncoding><DefaultCalibrator><PolynomialCalibrator>\n  <Term exponent=\"1\" coefficient=\"bad\"/>\n</PolynomialCalibrator></DefaultCalibrator></IntegerDataEncoding></IntegerParameterType></ParameterTypeSet></TelemetryMetaData></SpaceSystem>",
  "invalid_alarm_value" => "<SpaceSystem name=\"INST\"><TelemetryMetaData><ParameterTypeSet><IntegerParameterType name=\"T\"><DefaultAlarm><StaticAlarmRanges>\n  <WarningRange minInclusive=\"bad\"/>\n</StaticAlarmRanges></DefaultAlarm></IntegerParameterType></ParameterTypeSet></TelemetryMetaData></SpaceSystem>",
  "invalid_enumeration_value" => "<SpaceSystem name=\"INST\"><TelemetryMetaData><ParameterTypeSet><EnumeratedParameterType name=\"T\"><IntegerDataEncoding/><EnumerationList>\n  <Enumeration label=\"OFF\" value=\"bad\"/>\n</EnumerationList></EnumeratedParameterType></ParameterTypeSet></TelemetryMetaData></SpaceSystem>",
  "invalid_fixed_size" => "<SpaceSystem name=\"INST\"><TelemetryMetaData><ParameterTypeSet><StringParameterType name=\"T\"><StringDataEncoding><SizeInBits><Fixed>\n  <FixedValue>bad</FixedValue>\n</Fixed></SizeInBits></StringDataEncoding></StringParameterType></ParameterTypeSet></TelemetryMetaData></SpaceSystem>",
  "malformed_xml" => "<SpaceSystem name=\"INST\">\n  <TelemetryMetaData>\n</SpaceSystem>"
}

output = cases.map do |name, source|
  error = nil
  Tempfile.create(["xtce-diagnostic", ".xtce"]) do |file|
    file.write(source)
    file.flush
    begin
      Cosmos::PacketConfig.new.process_file(file.path, "INST")
    rescue StandardError => exception
      error = {
        "class" => exception.class.name,
        "message" => exception.message.lines.first.to_s.strip,
        "line" => exception.respond_to?(:line) ? exception.line : nil
      }
    end
  end
  { "name" => name, "source" => source, "error" => error }
end
puts JSON.generate(output)

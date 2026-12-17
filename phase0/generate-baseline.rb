#!/usr/bin/env ruby

require "digest"
require "fileutils"
require "json"
require "open3"
require "rbconfig"

FIXTURE = ARGV.fetch(0)
OUTPUT = ENV.fetch("PHASE0_OUTPUT", "/output")
COSMOS_ROOT = ENV.fetch("COSMOS_ROOT", "/cosmos")
FIXTURE_PATH = File.join(COSMOS_ROOT, FIXTURE)

raise "Unknown fixture: #{FIXTURE}" unless %w[demo install].include?(FIXTURE)

ENV["COSMOS_USERPATH"] = FIXTURE_PATH
ENV["COSMOS_NO_SIMPLECOV"] = "1"

$LOAD_PATH.unshift(File.join(COSMOS_ROOT, "lib"))
require "cosmos"
require "cosmos/tools/cmd_tlm_server/api"
require "cosmos/packet_logs/packet_log_writer"
require "cosmos/packet_logs/packet_log_reader"

GOLDEN = File.join(OUTPUT, "golden")
LOG_DIR = File.join(OUTPUT, "logs")
DIAGNOSTIC_DIR = File.join(OUTPUT, "diagnostics")

FileUtils.mkdir_p(GOLDEN)
FileUtils.mkdir_p(LOG_DIR)
FileUtils.mkdir_p(DIAGNOSTIC_DIR)

def write_jsonl(name, rows)
  path = File.join(GOLDEN, "#{name}.jsonl")
  File.open(path, "wb") do |file|
    rows.each do |row|
      file.puts(JSON.generate(row))
    end
  end
end

def fixed_time
  Time.utc(2024, 1, 1, 0, 0, 0, 123456)
end

def canonical_packet(packet)
  {
    "target" => packet.target_name,
    "packet" => packet.packet_name,
    "buffer_hex" => packet.buffer(false).unpack1("H*"),
    "received_time" => packet.received_time&.iso8601(6)
  }
end

def build_health_packet
  packet = Cosmos::System.telemetry.packet("INST", "HEALTH_STATUS").clone
  packet.buffer = "\x00" * packet.defined_length
  packet.write("CCSDSVER", 0, :RAW)
  packet.write("CCSDSTYPE", 0, :RAW)
  packet.write("CCSDSSHF", 0, :RAW)
  packet.write("CCSDSAPID", 1, :RAW)
  packet.write("CCSDSSEQFLAGS", "NOGROUP", :CONVERTED)
  packet.write("CCSDSSEQCNT", 0, :RAW)
  packet.write("CCSDSLENGTH", packet.buffer.length - 7, :RAW)
  packet.write("PKTID", 1, :RAW)
  packet.write("COLLECTS", 7, :RAW)
  packet.write("TEMP1", 50.0, :CONVERTED)
  packet.write("TEMP2", -20.0, :CONVERTED)
  packet.write("TEMP3", 85.0, :CONVERTED)
  packet.write("TEMP4", 0.0, :CONVERTED)
  packet.write("DURATION", 10.0, :RAW)
  packet.write("COLLECT_TYPE", "NORMAL", :CONVERTED)
  packet.write("ASCIICMD", "NOOP", :CONVERTED)
  packet.write("GROUND1STATUS", "CONNECTED", :CONVERTED)
  packet.write("GROUND2STATUS", "UNAVAILABLE", :CONVERTED)
  packet.received_time = fixed_time
  packet
end

def command_cases
  [
    {
      "case" => "INST_COLLECT_default_values",
      "packet" => Cosmos::System.commands.build_cmd(
        "INST",
        "COLLECT",
        "TYPE" => "NORMAL"
      ),
      "params" => {
        "TYPE" => "NORMAL"
      }
    },
    {
      "case" => "INST_COLLECT_values",
      "packet" => Cosmos::System.commands.build_cmd(
        "INST",
        "COLLECT",
        "TYPE" => "SPECIAL",
        "DURATION" => 2.5,
        "OPCODE" => 0x5A,
        "TEMP" => 12.25
      ),
      "params" => {
        "TYPE" => "SPECIAL",
        "DURATION" => 2.5,
        "OPCODE" => 0x5A,
        "TEMP" => 12.25
      }
    },
    {
      "case" => "INST_SETPARAMS_values",
      "packet" => Cosmos::System.commands.build_cmd(
        "INST",
        "SETPARAMS",
        "VALUE1" => 1,
        "VALUE2" => 2,
        "VALUE3" => 3,
        "VALUE4" => 4,
        "VALUE5" => 5
      ),
      "params" => {
        "VALUE1" => 1,
        "VALUE2" => 2,
        "VALUE3" => 3,
        "VALUE4" => 4,
        "VALUE5" => 5
      }
    }
  ]
end

def project_load
  name, error = Cosmos::System.load_configuration
  {
    "fixture" => FIXTURE,
    "configuration_name" => name,
    "error" => error&.message,
    "targets" => Cosmos::System.targets.keys.sort
  }
end

def command_bytes
  command_cases.map do |case_data|
    packet = case_data["packet"]
    {
      "fixture" => FIXTURE,
      "case" => case_data["case"],
      "params" => case_data["params"],
      "target" => packet.target_name,
      "packet" => packet.packet_name,
      "buffer_hex" => packet.buffer(false).unpack1("H*")
    }
  end
end

def decoded_telemetry
  packet = build_health_packet
  identified = Cosmos::System.telemetry.identify!(packet.buffer(false), ["INST"])
  raise "Could not identify HEALTH_STATUS" unless identified
  identified.received_time = fixed_time

  {
    "fixture" => FIXTURE,
    "case" => "INST_HEALTH_STATUS",
    "buffer_hex" => packet.buffer(false).unpack1("H*"),
    "values" => identified.read_all(:CONVERTED)
  }
end

def limits_transitions
  packet = Cosmos::System.telemetry.packet("INST", "HEALTH_STATUS").clone
  packet.buffer = "\x00" * packet.defined_length
  packet.write("TEMP1", 0.0, :CONVERTED)
  packet.received_time = fixed_time

  [0.0, -75.0, -80.0, 65.0, 85.0].map do |value|
    packet.write("TEMP1", value, :CONVERTED)
    packet.check_limits(:DEFAULT, true)
    {
      "value" => value,
      "limits_state" => packet.items["TEMP1"].limits.state.to_s
    }
  end
end

def packet_log_artifacts
  packet = build_health_packet
  Cosmos::System.telemetry.packet("SYSTEM", "META").received_time = fixed_time
  writer = Cosmos::PacketLogWriter.new(
    :TLM,
    "phase0",
    true,
    nil,
    2_000_000_000,
    LOG_DIR,
    false
  )
  writer.write(packet)
  source = writer.filename
  writer.stop

  raise "Packet log filename is missing" unless source

  binary_dir = File.join(GOLDEN, "packet_logs")
  FileUtils.mkdir_p(binary_dir)
  binary_path = File.join(binary_dir, "phase0.bin")
  FileUtils.rm_f(binary_path)
  FileUtils.cp(source, binary_path)

  reader = Cosmos::PacketLogReader.new
  packets = []
  reader.each(binary_path, true) do |read_packet|
    packets << canonical_packet(read_packet)
  end

  {
    "fixture" => FIXTURE,
    "case" => "INST_HEALTH_STATUS",
    "log_type" => writer.instance_variable_get(:@log_type).to_s,
    "configuration_name" => reader.configuration_name,
    "hostname" => reader.hostname,
    "file" => "golden/packet_logs/phase0.bin",
    "size" => File.size(binary_path),
    "sha256" => Digest::SHA256.file(binary_path).hexdigest,
    "packets" => packets
  }
end

def replay_sequence
  binary_path = File.join(GOLDEN, "packet_logs", "phase0.bin")
  reader = Cosmos::PacketLogReader.new
  offsets = reader.packet_offsets(binary_path)
  sequence = []
  reader.each(binary_path, true) do |packet|
    sequence << canonical_packet(packet)
  end

  {
    "fixture" => FIXTURE,
    "case" => "INST_HEALTH_STATUS",
    "offsets" => offsets,
    "sequence" => sequence
  }
end

class Phase0Api
  include Cosmos::Api

  def initialize
    super
  end
end

def server_api_responses
  api = Phase0Api.new
  packet = build_health_packet
  Cosmos::System.telemetry.packet("INST", "HEALTH_STATUS").buffer = packet.buffer(false)
  {
    "fixture" => FIXTURE,
    "get_target_list" => api.get_target_list,
    "get_cmd_list" => api.get_cmd_list("INST"),
    "get_tlm_list" => api.get_tlm_list("INST"),
    "get_cmd_param_list" => api.get_cmd_param_list("INST", "COLLECT"),
    "get_tlm_item_list" => api.get_tlm_item_list("INST", "HEALTH_STATUS"),
    "get_tlm_packet" => api.get_tlm_packet("INST", "HEALTH_STATUS", "CONVERTED")
  }
end

def diagnostic_process(file)
  child_script = <<~'RUBY'
    require "json"
    require "cosmos"
    begin
      Cosmos::System.instance(ARGV.fetch(0))
      puts JSON.generate("class" => nil, "message" => nil)
    rescue Exception => error
      puts JSON.generate(
        "class" => error.class.name,
        "message" => error.message,
        "backtrace" => error.backtrace&.first(5)
      )
    end
  RUBY

  stdout, stderr, status = Open3.capture3(
    RbConfig.ruby,
    "-I",
    File.join(COSMOS_ROOT, "lib"),
    "-e",
    child_script,
    file,
    chdir: COSMOS_ROOT
  )

  {
    "file" => file,
    "exit_status" => status.exitstatus,
    "stdout" => stdout,
    "stderr" => stderr,
    "result" => JSON.parse(stdout)
  }
end

def configuration_diagnostics
  load_result = project_load
  malformed = File.join(DIAGNOSTIC_DIR, "malformed-system.txt")
  missing = File.join(DIAGNOSTIC_DIR, "missing-system.txt")
  File.write(malformed, "BOGUS_KEYWORD value\n")
  FileUtils.rm_f(missing)

  [
    {
      "fixture" => FIXTURE,
      "case" => "project_load",
      "result" => load_result
    },
    {
      "fixture" => FIXTURE,
      "case" => "malformed_system",
      "result" => diagnostic_process(malformed)
    },
    {
      "fixture" => FIXTURE,
      "case" => "missing_system",
      "result" => diagnostic_process(missing)
    }
  ]
end

project_load

if FIXTURE == "demo"
  write_jsonl("command_bytes", command_bytes)
  write_jsonl("decoded_telemetry", [decoded_telemetry])
  write_jsonl("limits_transitions", limits_transitions)
  write_jsonl("packet_logs", [packet_log_artifacts])
  write_jsonl("replay_sequences", [replay_sequence])
  write_jsonl("server_api_responses", [server_api_responses])
end

write_jsonl("configuration_diagnostics", configuration_diagnostics)

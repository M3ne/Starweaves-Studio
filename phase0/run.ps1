$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
$image = "starweaves-cosmos-phase0:4.5.2"
$demoOutput = Join-Path $root "corpus\phase0-demo"
$installOutput = Join-Path $root "corpus\phase0-install"
$inventoryOutput = Join-Path $root "corpus\phase0-inventory"
$goldenOutput = Join-Path $root "corpus\golden"

New-Item -ItemType Directory -Force $demoOutput | Out-Null
New-Item -ItemType Directory -Force $installOutput | Out-Null
New-Item -ItemType Directory -Force $inventoryOutput | Out-Null
New-Item -ItemType Directory -Force (Join-Path $goldenOutput "packet_logs") | Out-Null

Push-Location $root
try {
    docker build -t $image -f "phase0/Dockerfile" .
    docker run --rm --hostname phase0 -v "${demoOutput}:/output" $image `
        ruby /phase0/generate-baseline.rb demo
    docker run --rm --hostname phase0 -v "${installOutput}:/output" $image `
        ruby /phase0/generate-baseline.rb install
    docker run --rm -v "${inventoryOutput}:/output" $image `
        ruby /phase0/inventory.rb
}
finally {
    Pop-Location
}

$demoGolden = Join-Path $demoOutput "golden"
$installGolden = Join-Path $installOutput "golden"

foreach ($name in @(
    "command_bytes.jsonl",
    "decoded_telemetry.jsonl",
    "limits_transitions.jsonl",
    "packet_logs.jsonl",
    "replay_sequences.jsonl",
    "server_api_responses.jsonl"
)) {
    Copy-Item (Join-Path $demoGolden $name) (Join-Path $goldenOutput $name)
}

$binaryOutput = Join-Path $goldenOutput "packet_logs\phase0.bin"
Remove-Item -Force $binaryOutput -ErrorAction SilentlyContinue
Copy-Item (Join-Path $demoGolden "packet_logs\phase0.bin") $binaryOutput

Get-Content `
    (Join-Path $demoGolden "configuration_diagnostics.jsonl"),
    (Join-Path $installGolden "configuration_diagnostics.jsonl") |
    Out-File -Encoding ascii (Join-Path $goldenOutput "configuration_diagnostics.jsonl")

foreach ($name in @(
    "config_keywords.json",
    "server_api_methods.json",
    "source_counts.json",
    "interface_protocols.json"
)) {
    Copy-Item `
        (Join-Path $inventoryOutput "inventory\$name") `
        (Join-Path $root "corpus\inventory\$name")
}

python (Join-Path $root "scripts\validate-corpus.py")

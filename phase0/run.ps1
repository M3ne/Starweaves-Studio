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
    foreach ($fixture in @("demo", "install")) {
        $snapshot = docker run --rm --entrypoint ruby $image /phase0/packet-model.rb $fixture
        if ($LASTEXITCODE -ne 0) {
            throw "Could not generate packet model for $fixture"
        }
        $json = $snapshot | ConvertFrom-Json
        if ($json.fixture -ne $fixture -or -not $json.packets -or -not $json.conversion_cases -or -not $json.limits_processor_cases -or -not $json.limits_response_cases -or -not $json.limits_group_cases -or $null -eq $json.limits_groups) {
            throw "Invalid packet model for $fixture"
        }
        $path = Join-Path $goldenOutput "packet_model_$fixture.jsonl"
        [System.IO.File]::WriteAllText(
            $path,
            (($snapshot -join "`n") + "`n"),
            (New-Object System.Text.UTF8Encoding($false))
        )
    }
    $metaSnapshot = docker run --rm --entrypoint ruby $image /phase0/system-meta.rb
    if ($LASTEXITCODE -ne 0) {
        throw "Could not generate SYSTEM META cases"
    }
    $metaCases = $metaSnapshot | ConvertFrom-Json
    if (@($metaCases).Count -ne 9) {
        throw "Invalid SYSTEM META cases"
    }
    [System.IO.File]::WriteAllText(
        (Join-Path $goldenOutput "system_meta_cases.json"),
        (($metaSnapshot -join "`n") + "`n"),
        (New-Object System.Text.UTF8Encoding($false))
    )
    $diagnosticSnapshot = docker run --rm --entrypoint ruby $image /phase0/packet-diagnostics.rb
    if ($LASTEXITCODE -ne 0) {
        throw "Could not generate packet diagnostic cases"
    }
    $diagnosticCases = $diagnosticSnapshot | ConvertFrom-Json
    if (@($diagnosticCases).Count -ne 11) {
        throw "Invalid packet diagnostic cases"
    }
    [System.IO.File]::WriteAllText(
        (Join-Path $goldenOutput "packet_diagnostic_cases.json"),
        (($diagnosticSnapshot -join "`n") + "`n"),
        (New-Object System.Text.UTF8Encoding($false))
    )
    $groupSnapshot = docker run --rm --entrypoint ruby $image /phase0/limits-group-files.rb
    if ($LASTEXITCODE -ne 0) {
        throw "Could not generate cross-file limits group cases"
    }
    $groupCases = $groupSnapshot | ConvertFrom-Json
    if (@($groupCases.sources).Count -ne 2 -or $null -eq $groupCases.groups) {
        throw "Invalid cross-file limits group cases"
    }
    [System.IO.File]::WriteAllText(
        (Join-Path $goldenOutput "limits_group_files.json"),
        (($groupSnapshot -join "`n") + "`n"),
        (New-Object System.Text.UTF8Encoding($false))
    )
    $xtceSnapshot = docker run --rm --entrypoint ruby $image /phase0/xtce-basic.rb
    if ($LASTEXITCODE -ne 0) {
        throw "Could not generate XTCE reference"
    }
    $xtceCase = $xtceSnapshot | ConvertFrom-Json
    if ($xtceCase.target -ne "INST" -or $xtceCase.name -ne "STATUS" -or @($xtceCase.items).Count -ne 1) {
        throw "Invalid XTCE reference"
    }
    [System.IO.File]::WriteAllText(
        (Join-Path $goldenOutput "xtce_basic.json"),
        (($xtceSnapshot -join "`n") + "`n"),
        (New-Object System.Text.UTF8Encoding($false))
    )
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

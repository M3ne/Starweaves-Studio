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
    if (@($metaCases).Count -ne 10) {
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
    if (@($diagnosticCases).Count -ne 16) {
        throw "Invalid packet diagnostic cases"
    }
    [System.IO.File]::WriteAllText(
        (Join-Path $goldenOutput "packet_diagnostic_cases.json"),
        (($diagnosticSnapshot -join "`n") + "`n"),
        (New-Object System.Text.UTF8Encoding($false))
    )
    $configurationDiagnosticSnapshot = docker run --rm --entrypoint ruby $image /phase0/configuration-diagnostics.rb
    if ($LASTEXITCODE -ne 0) {
        throw "Could not generate configuration diagnostic cases"
    }
    $configurationDiagnosticCases = $configurationDiagnosticSnapshot | ConvertFrom-Json
    if (@($configurationDiagnosticCases).Count -ne 14) {
        throw "Invalid configuration diagnostic cases"
    }
    [System.IO.File]::WriteAllText(
        (Join-Path $goldenOutput "configuration_diagnostics.json"),
        (($configurationDiagnosticSnapshot -join "`n") + "`n"),
        (New-Object System.Text.UTF8Encoding($false))
    )
    $limitsSnapshot = docker run --rm --entrypoint ruby $image /phase0/limits-diagnostics.rb
    if ($LASTEXITCODE -ne 0) {
        throw "Could not generate limits diagnostic cases"
    }
    $limitsCases = $limitsSnapshot | ConvertFrom-Json
    if (@($limitsCases).Count -ne 64) {
        throw "Invalid limits diagnostic cases"
    }
    [System.IO.File]::WriteAllText(
        (Join-Path $goldenOutput "limits_diagnostics.json"),
        (($limitsSnapshot -join "`n") + "`n"),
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
    $targetOrderSnapshot = docker run --rm --entrypoint ruby $image /phase0/limits-group-target-order.rb
    if ($LASTEXITCODE -ne 0) {
        throw "Could not generate target-order limits group cases"
    }
    $targetOrder = $targetOrderSnapshot | ConvertFrom-Json
    if (@($targetOrder.explicit.groups.SHARED).Count -ne 2 -or @($targetOrder.automatic.groups.SHARED).Count -ne 2 -or @($targetOrder.alias.groups.SHARED).Count -ne 2 -or @($targetOrder.alias_before_auto.groups.SHARED).Count -ne 2 -or @($targetOrder.auto_before_alias.groups.SHARED).Count -ne 3 -or @($targetOrder.nil_alias.groups.SHARED).Count -ne 2) {
        throw "Invalid target-order limits group cases"
    }
    [System.IO.File]::WriteAllText(
        (Join-Path $goldenOutput "limits_group_target_order.json"),
        (($targetOrderSnapshot -join "`n") + "`n"),
        (New-Object System.Text.UTF8Encoding($false))
    )
    $targetFilenameSnapshot = docker run --rm --entrypoint ruby $image /phase0/target-filenames.rb
    if ($LASTEXITCODE -ne 0) {
        throw "Could not generate target filename reference"
    }
    $targetFilename = $targetFilenameSnapshot | ConvertFrom-Json
    if (@($targetFilename.cases).Count -ne 13) {
        throw "Invalid target filename reference"
    }
    [System.IO.File]::WriteAllText(
        (Join-Path $goldenOutput "target_filenames.json"),
        (($targetFilenameSnapshot -join "`n") + "`n"),
        (New-Object System.Text.UTF8Encoding($false))
    )
    $conversionOverrideSnapshot = docker run --rm --entrypoint ruby $image /phase0/conversion-overrides.rb
    if ($LASTEXITCODE -ne 0) {
        throw "Could not generate conversion override reference"
    }
    $conversionOverride = $conversionOverrideSnapshot | ConvertFrom-Json
    if (-not $conversionOverride.source -or -not $conversionOverride.read -or -not $conversionOverride.write -or
        $conversionOverride.custom_read.class -ne "Phase0CustomConversion" -or
        $conversionOverride.custom_write.class -ne "Phase0CustomConversion") {
        throw "Invalid conversion override reference"
    }
    [System.IO.File]::WriteAllText(
        (Join-Path $goldenOutput "conversion_overrides.json"),
        (($conversionOverrideSnapshot -join "`n") + "`n"),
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
    $xtceCommandSnapshot = docker run --rm --entrypoint ruby $image /phase0/xtce-command.rb
    if ($LASTEXITCODE -ne 0) {
        throw "Could not generate XTCE command reference"
    }
    $xtceCommand = $xtceCommandSnapshot | ConvertFrom-Json
    if ($xtceCommand.target -ne "INST" -or $xtceCommand.name -ne "SET" -or @($xtceCommand.items).Count -ne 3) {
        throw "Invalid XTCE command reference"
    }
    [System.IO.File]::WriteAllText(
        (Join-Path $goldenOutput "xtce_command.json"),
        (($xtceCommandSnapshot -join "`n") + "`n"),
        (New-Object System.Text.UTF8Encoding($false))
    )
    $xtceCalibrationSnapshot = docker run --rm --entrypoint ruby $image /phase0/xtce-calibration.rb
    if ($LASTEXITCODE -ne 0) {
        throw "Could not generate XTCE calibration reference"
    }
    $xtceCalibration = $xtceCalibrationSnapshot | ConvertFrom-Json
    if (@($xtceCalibration.telemetry.limits).Count -ne 4 -or @($xtceCalibration.command.coefficients).Count -ne 2) {
        throw "Invalid XTCE calibration reference"
    }
    [System.IO.File]::WriteAllText(
        (Join-Path $goldenOutput "xtce_calibration.json"),
        (($xtceCalibrationSnapshot -join "`n") + "`n"),
        (New-Object System.Text.UTF8Encoding($false))
    )
    $xtceArraySnapshot = docker run --rm --entrypoint ruby $image /phase0/xtce-array.rb
    if ($LASTEXITCODE -ne 0) {
        throw "Could not generate XTCE array reference"
    }
    $xtceArray = $xtceArraySnapshot | ConvertFrom-Json
    if (@($xtceArray.packets).Count -ne 1 -or @($xtceArray.items).Count -ne 2) {
        throw "Invalid XTCE array reference"
    }
    [System.IO.File]::WriteAllText(
        (Join-Path $goldenOutput "xtce_array.json"),
        (($xtceArraySnapshot -join "`n") + "`n"),
        (New-Object System.Text.UTF8Encoding($false))
    )
    $xtceDiagnosticsSnapshot = docker run --rm --entrypoint ruby $image /phase0/xtce-diagnostics.rb
    if ($LASTEXITCODE -ne 0) {
        throw "Could not generate XTCE diagnostic reference"
    }
    $xtceDiagnostics = $xtceDiagnosticsSnapshot | ConvertFrom-Json
    if (@($xtceDiagnostics).Count -ne 14 -or @($xtceDiagnostics | Where-Object { $null -eq $_.error }).Count -ne 0) {
        throw "Invalid XTCE diagnostic reference"
    }
    [System.IO.File]::WriteAllText(
        (Join-Path $goldenOutput "xtce_diagnostics.json"),
        (($xtceDiagnosticsSnapshot -join "`n") + "`n"),
        (New-Object System.Text.UTF8Encoding($false))
    )
    $xtceCommandArraySnapshot = docker run --rm --entrypoint ruby $image /phase0/xtce-command-array.rb
    if ($LASTEXITCODE -ne 0) {
        throw "Could not generate XTCE command array reference"
    }
    $xtceCommandArray = $xtceCommandArraySnapshot | ConvertFrom-Json
    if (@($xtceCommandArray.packets).Count -ne 2) {
        throw "Invalid XTCE command array reference"
    }
    [System.IO.File]::WriteAllText(
        (Join-Path $goldenOutput "xtce_command_array.json"),
        (($xtceCommandArraySnapshot -join "`n") + "`n"),
        (New-Object System.Text.UTF8Encoding($false))
    )
    $xtceEnumsSnapshot = docker run --rm --entrypoint ruby $image /phase0/xtce-enums.rb
    if ($LASTEXITCODE -ne 0) {
        throw "Could not generate XTCE enumeration reference"
    }
    $xtceEnums = $xtceEnumsSnapshot | ConvertFrom-Json
    if ($xtceEnums.telemetry.states.ON -ne 1 -or @($xtceEnums.commands).Count -ne 2) {
        throw "Invalid XTCE enumeration reference"
    }
    [System.IO.File]::WriteAllText(
        (Join-Path $goldenOutput "xtce_enums.json"),
        (($xtceEnumsSnapshot -join "`n") + "`n"),
        (New-Object System.Text.UTF8Encoding($false))
    )
    $xtceRestrictionsSnapshot = docker run --rm --entrypoint ruby $image /phase0/xtce-restrictions.rb
    if ($LASTEXITCODE -ne 0) {
        throw "Could not generate XTCE restriction reference"
    }
    $xtceRestrictions = $xtceRestrictionsSnapshot | ConvertFrom-Json
    if ($xtceRestrictions.telemetry.id_value -ne 5 -or $xtceRestrictions.command.id_value -ne 7) {
        throw "Invalid XTCE restriction reference"
    }
    [System.IO.File]::WriteAllText(
        (Join-Path $goldenOutput "xtce_restrictions.json"),
        (($xtceRestrictionsSnapshot -join "`n") + "`n"),
        (New-Object System.Text.UTF8Encoding($false))
    )
    $xtceStringsSnapshot = docker run --rm --entrypoint ruby $image /phase0/xtce-strings.rb
    if ($LASTEXITCODE -ne 0) {
        throw "Could not generate XTCE string reference"
    }
    $xtceStrings = $xtceStringsSnapshot | ConvertFrom-Json
    if (@($xtceStrings.packets).Count -ne 2) {
        throw "Invalid XTCE string reference"
    }
    [System.IO.File]::WriteAllText(
        (Join-Path $goldenOutput "xtce_strings.json"),
        (($xtceStringsSnapshot -join "`n") + "`n"),
        (New-Object System.Text.UTF8Encoding($false))
    )
    $xtceOffsetsSnapshot = docker run --rm --entrypoint ruby $image /phase0/xtce-offsets.rb
    if ($LASTEXITCODE -ne 0) {
        throw "Could not generate XTCE offset reference"
    }
    $xtceOffsets = $xtceOffsetsSnapshot | ConvertFrom-Json
    if (@($xtceOffsets.items).Count -ne 5) {
        throw "Invalid XTCE offset reference"
    }
    [System.IO.File]::WriteAllText(
        (Join-Path $goldenOutput "xtce_offsets.json"),
        (($xtceOffsetsSnapshot -join "`n") + "`n"),
        (New-Object System.Text.UTF8Encoding($false))
    )
    $xtceByteOrderSnapshot = docker run --rm --entrypoint ruby $image /phase0/xtce-byte-order.rb
    if ($LASTEXITCODE -ne 0) {
        throw "Could not generate XTCE byte-order reference"
    }
    $xtceByteOrder = $xtceByteOrderSnapshot | ConvertFrom-Json
    if (@($xtceByteOrder.telemetry).Count -ne 2 -or @($xtceByteOrder.command).Count -ne 4) {
        throw "Invalid XTCE byte-order reference"
    }
    [System.IO.File]::WriteAllText(
        (Join-Path $goldenOutput "xtce_byte_order.json"),
        (($xtceByteOrderSnapshot -join "`n") + "`n"),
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

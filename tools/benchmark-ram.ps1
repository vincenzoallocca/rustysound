[CmdletBinding()]
param (
    [Parameter(Mandatory = $true)]
    [ValidateScript({ Test-Path -LiteralPath $_ -PathType Leaf })]
    [string]$BeforeExe,

    [Parameter(Mandatory = $true)]
    [ValidateScript({ Test-Path -LiteralPath $_ -PathType Leaf })]
    [string]$AfterExe,

    [Parameter(Mandatory = $true)]
    [ValidatePattern('^[A-Za-z0-9]+(?:-[A-Za-z0-9]+)*$')]
    [string]$BeforeLanguage,

    [ValidateRange(1, 10)]
    [int]$Runs = 3,

    [ValidateRange(1, 300)]
    [int]$WarmupSeconds = 30,

    [ValidateRange(10, 600)]
    [int]$SampleCount = 60,

    [ValidateRange(1, 10)]
    [int]$IntervalSeconds = 1,

    [string]$CsvPath = ".\fxsound-ram-samples.csv"
)

$ErrorActionPreference = "Stop"

$BeforeExe = (Resolve-Path -LiteralPath $BeforeExe).Path
$AfterExe = (Resolve-Path -LiteralPath $AfterExe).Path
if ([string]::Equals($BeforeExe, $AfterExe, [StringComparison]::OrdinalIgnoreCase)) {
    throw "BeforeExe and AfterExe must point to different builds."
}
$benchmarkProcessNames = @(
    [IO.Path]::GetFileNameWithoutExtension($BeforeExe)
    [IO.Path]::GetFileNameWithoutExtension($AfterExe)
) | Select-Object -Unique

function Get-MedianMiB {
    param (
        [Parameter(Mandatory = $true)]
        [double[]]$Values
    )

    $sorted = @($Values | Sort-Object)
    $middle = [int][Math]::Floor($sorted.Count / 2)
    if (($sorted.Count % 2) -eq 1) {
        return [Math]::Round([double]$sorted[$middle], 2)
    }

    return [Math]::Round((([double]$sorted[$middle - 1] + [double]$sorted[$middle]) / 2), 2)
}

function Assert-NoBenchmarkProcesses {
    param (
        [Parameter(Mandatory = $true)]
        [string[]]$ProcessNames
    )

    foreach ($name in $ProcessNames) {
        if (Get-Process -Name $name -ErrorAction SilentlyContinue) {
            throw "Close all existing $name processes before running the benchmark."
        }
    }
}

function Invoke-RamSamples {
    param (
        [Parameter(Mandatory = $true)]
        [string]$Variant,

        [Parameter(Mandatory = $true)]
        [string]$Executable,

        [Parameter(Mandatory = $true)]
        [string[]]$ProcessNames,

        [string[]]$Arguments = @()
    )

    Assert-NoBenchmarkProcesses -ProcessNames $ProcessNames

    $process = $null
    try {
        $workingDirectory = [IO.Path]::GetDirectoryName($Executable)
        if ($Arguments.Count -gt 0) {
            $process = Start-Process -FilePath $Executable -ArgumentList $Arguments `
                -WorkingDirectory $workingDirectory -PassThru -ErrorAction Stop
        }
        else {
            $process = Start-Process -FilePath $Executable `
                -WorkingDirectory $workingDirectory -PassThru -ErrorAction Stop
        }

        Start-Sleep -Seconds $WarmupSeconds
        $process.Refresh()
        if ($process.HasExited) {
            throw "$Variant build exited during the $WarmupSeconds-second warm-up."
        }

        $samples = @()
        for ($sample = 1; $sample -le $SampleCount; $sample++) {
            $process.Refresh()
            if ($process.HasExited) {
                throw "$Variant build exited during RAM sampling."
            }

            $samples += [PSCustomObject]@{
                Variant        = $Variant
                Sample         = $sample
                SampledAtUtc   = [DateTime]::UtcNow.ToString("o")
                WorkingSetMiB  = [Math]::Round($process.WorkingSet64 / 1MB, 2)
                PrivateBytesMiB = [Math]::Round($process.PrivateMemorySize64 / 1MB, 2)
            }

            if ($sample -lt $SampleCount) {
                Start-Sleep -Seconds $IntervalSeconds
            }
        }

        return $samples
    }
    finally {
        if ($null -ne $process) {
            $process.Refresh()
            if (-not $process.HasExited) {
                $null = $process.CloseMainWindow()
                if (-not $process.WaitForExit(10000)) {
                    $process.Refresh()
                    if (-not $process.HasExited) {
                        $process.Kill()
                        $process.WaitForExit()
                    }
                }
            }
            $process.Dispose()
        }
    }
}

$allSamples = New-Object 'System.Collections.Generic.List[object]'
$runSummaries = @()
for ($round = 1; $round -le $Runs; $round++) {
    $before = [PSCustomObject]@{
        Variant    = "Before"
        Executable = $BeforeExe
        Arguments  = @("--language=$BeforeLanguage")
    }
    $after = [PSCustomObject]@{
        Variant    = "After"
        Executable = $AfterExe
        Arguments  = @()
    }

    if (($round % 2) -eq 1) {
        $order = @($before, $after)
    }
    else {
        $order = @($after, $before)
    }

    foreach ($item in $order) {
        $runSamples = @(Invoke-RamSamples -Variant $item.Variant `
            -Executable $item.Executable -ProcessNames $benchmarkProcessNames `
            -Arguments $item.Arguments)
        foreach ($sample in $runSamples) {
            $allSamples.Add($sample)
        }

        $runSummaries += [PSCustomObject]@{
            Variant          = $item.Variant
            Round            = $round
            WorkingSetMiB    = Get-MedianMiB -Values @($runSamples | ForEach-Object { $_.WorkingSetMiB })
            PrivateBytesMiB  = Get-MedianMiB -Values @($runSamples | ForEach-Object { $_.PrivateBytesMiB })
        }
    }
}

$summary = @(
    foreach ($variant in @("Before", "After")) {
        $runsForVariant = @($runSummaries | Where-Object { $_.Variant -eq $variant })
        [PSCustomObject]@{
            Variant         = $variant
            WorkingSetMiB   = Get-MedianMiB -Values @($runsForVariant | ForEach-Object { $_.WorkingSetMiB })
            PrivateBytesMiB = Get-MedianMiB -Values @($runsForVariant | ForEach-Object { $_.PrivateBytesMiB })
        }
    }
)

$beforeSummary = $summary | Where-Object { $_.Variant -eq "Before" }
$afterSummary = $summary | Where-Object { $_.Variant -eq "After" }
$comparison = @(
    foreach ($metric in @("WorkingSetMiB", "PrivateBytesMiB")) {
        $beforeValue = [double]$beforeSummary.$metric
        $afterValue = [double]$afterSummary.$metric
        $reductionPercent = $null
        if ($beforeValue -gt 0) {
            $reductionPercent = [Math]::Round((($beforeValue - $afterValue) / $beforeValue) * 100, 2)
        }
        [PSCustomObject]@{
            Metric              = $metric
            BeforeMiB           = $beforeValue
            AfterMiB            = $afterValue
            SavedMiB            = [Math]::Round($beforeValue - $afterValue, 2)
            ReductionPercent    = $reductionPercent
        }
    }
)

$csvFullPath = [IO.Path]::GetFullPath($CsvPath)
$summaryPath = [IO.Path]::ChangeExtension($csvFullPath, ".summary.csv")
$allSamples | Export-Csv -LiteralPath $csvFullPath -NoTypeInformation -Encoding UTF8
$comparison | Export-Csv -LiteralPath $summaryPath -NoTypeInformation -Encoding UTF8

Write-Host "Baseline language: $BeforeLanguage"
Write-Host "Runs per build: $Runs; warm-up: ${WarmupSeconds}s; samples per run: $SampleCount every ${IntervalSeconds}s"
$comparison | Format-Table -AutoSize
Write-Host "Raw samples written to: $csvFullPath"
Write-Host "Comparison summary written to: $summaryPath"

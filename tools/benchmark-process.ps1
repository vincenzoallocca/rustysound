[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$ProcessName,
    [ValidateRange(5, 3600)]
    [int]$DurationSeconds = 120,
    [ValidateRange(1, 10)]
    [int]$IntervalSeconds = 1,
    [string]$OutputPath = ".\\rustysound-benchmark.csv"
)

$ErrorActionPreference = "Stop"
$processorCount = [Environment]::ProcessorCount
$previousCpu = @{}
$rows = [System.Collections.Generic.List[object]]::new()
$sampleCount = [Math]::Ceiling($DurationSeconds / $IntervalSeconds)

Write-Host "Sampling process '$ProcessName' for $DurationSeconds seconds..."
Write-Host "Close unrelated applications and keep the audio workload consistent."

for ($sample = 0; $sample -lt $sampleCount; $sample++) {
    $timestamp = [DateTimeOffset]::Now
    $processes = @(Get-Process -Name $ProcessName -ErrorAction SilentlyContinue)

    foreach ($process in $processes) {
        $cpuSeconds = [double]$process.CPU
        $cpuPercent = 0.0

        if ($previousCpu.ContainsKey($process.Id)) {
            $delta = [Math]::Max(0.0, $cpuSeconds - $previousCpu[$process.Id])
            $cpuPercent = 100.0 * $delta / ($IntervalSeconds * $processorCount)
        }
        $previousCpu[$process.Id] = $cpuSeconds

        $rows.Add([pscustomobject]@{
            Timestamp       = $timestamp.ToString("o")
            ProcessName     = $process.ProcessName
            ProcessId       = $process.Id
            WorkingSetMB    = [Math]::Round($process.WorkingSet64 / 1MB, 2)
            PrivateBytesMB  = [Math]::Round($process.PrivateMemorySize64 / 1MB, 2)
            PagedMemoryMB   = [Math]::Round($process.PagedMemorySize64 / 1MB, 2)
            CpuSeconds      = [Math]::Round($cpuSeconds, 3)
            CpuPercent      = [Math]::Round($cpuPercent, 2)
            ThreadCount     = $process.Threads.Count
            HandleCount     = $process.HandleCount
        })
    }

    Start-Sleep -Seconds $IntervalSeconds
}

if ($rows.Count -eq 0) {
    throw "No process named '$ProcessName' was found during the sampling window."
}

$rows | Export-Csv -NoTypeInformation -Encoding UTF8 -Path $OutputPath
Write-Host "Saved $($rows.Count) samples to $OutputPath"

$rows |
    Group-Object ProcessName |
    ForEach-Object {
        $private = @($_.Group | ForEach-Object { $_.PrivateBytesMB } | Sort-Object)
        $working = @($_.Group | ForEach-Object { $_.WorkingSetMB } | Sort-Object)
        $cpu = @($_.Group | ForEach-Object { $_.CpuPercent } | Sort-Object)
        $middle = [Math]::Floor($private.Count / 2)
        [pscustomobject]@{
            ProcessName       = $_.Name
            Samples           = $_.Count
            MedianPrivateMB   = $private[$middle]
            MedianWorkingMB   = $working[$middle]
            MedianCpuPercent  = $cpu[$middle]
        }
    } | Format-Table -AutoSize

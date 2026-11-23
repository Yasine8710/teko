# Measures idle RAM and CPU of a running teko.exe started from this repo. Usage: budget.ps1 -Exe <path>
param([string]$Exe = "$PSScriptRoot\..\src\target\release\teko.exe")
$ErrorActionPreference = 'Stop'
$p = Start-Process $Exe -PassThru
Start-Sleep 8
$p.Refresh(); $cpu0 = $p.TotalProcessorTime
Start-Sleep 10
$p.Refresh()
$cpuPct = ($p.TotalProcessorTime - $cpu0).TotalMilliseconds / (10000 * [Environment]::ProcessorCount) * 100
$ramMb = [math]::Round($p.PrivateMemorySize64 / 1MB, 1)
$wsMb = [math]::Round($p.WorkingSet64 / 1MB, 1)
Stop-Process -Id $p.Id
"idle RAM: $ramMb MB (budget < 60)"
"idle CPU: $([math]::Round($cpuPct,2)) % (budget ~0)"
Write-Host "working set: $wsMb MB (context only)"
if ($ramMb -ge 60 -or $cpuPct -ge 0.5) { exit 1 }

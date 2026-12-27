param([string]$Name, [string]$Chars = "", [string]$Keys = "", [Parameter(ValueFromRemainingArguments=$true)][string[]]$Rest)
$env:LILTMD_DATA_DIR = "$PSScriptRoot\..\target\liltmd-test-data"
if ($Chars -ne "") { $env:LILTMD_TYPE = $Chars } else { Remove-Item Env:LILTMD_TYPE -ErrorAction SilentlyContinue }
if ($Keys -ne "") { $env:LILTMD_KEYS = $Keys } else { Remove-Item Env:LILTMD_KEYS -ErrorAction SilentlyContinue }
$shot = "$PSScriptRoot\$Name.png"
if (Test-Path $shot) { Remove-Item $shot -ErrorAction SilentlyContinue }
$argList = @("--screenshot", "`"$shot`"") + ($Rest | ForEach-Object { if ($_ -match "\s") { "`"$_`"" } else { $_ } })
$p = Start-Process -FilePath "$PSScriptRoot\..\target\debug\liltmd.exe" -ArgumentList $argList -PassThru -RedirectStandardOutput "$PSScriptRoot\run.out" -RedirectStandardError "$PSScriptRoot\run.err"
$null = $p.Handle
if (-not $p.WaitForExit(40000)) { $p.Kill(); Write-Output "TIMEOUT $Name" }
$o = Get-Content "$PSScriptRoot\run.out" -ErrorAction SilentlyContinue | Select-Object -Last 1
$e = Get-Content "$PSScriptRoot\run.err" -ErrorAction SilentlyContinue | Where-Object { $_ -match "panicked|stack overflow|thread '.*' " } | Select-Object -Last 3
$ok = Test-Path $shot
Write-Output "$Name => exit=$($p.ExitCode) shot=$ok $o"
if ($e) { Write-Output "  PANIC: $($e -join ' | ')" }
Remove-Item Env:LILTMD_TYPE -ErrorAction SilentlyContinue; Remove-Item Env:LILTMD_KEYS -ErrorAction SilentlyContinue

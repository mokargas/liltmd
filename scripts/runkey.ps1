param([string]$Name, [Parameter(ValueFromRemainingArguments=$true)][string[]]$Rest)
$env:LILTMD_DATA_DIR = "$PSScriptRoot\..\target\liltmd-test-data"
$argList = @("--screenshot", "`"$PSScriptRoot\$Name.png`"") + ($Rest | ForEach-Object { if ($_ -match "\s") { "`"$_`"" } else { $_ } })
$p = Start-Process -FilePath "$PSScriptRoot\..\target\debug\liltmd.exe" -ArgumentList $argList -PassThru -RedirectStandardOutput "$PSScriptRoot\run.out" -RedirectStandardError "$PSScriptRoot\run.err"
if (-not $p.WaitForExit(30000)) { $p.Kill(); Write-Output "TIMEOUT $Name" }
$o = Get-Content "$PSScriptRoot\run.out" -ErrorAction SilentlyContinue | Select-Object -Last 1
Write-Output "$Name => exit=$($p.ExitCode) $o"
$e = Get-Content "$PSScriptRoot\run.err" -ErrorAction SilentlyContinue | Select-Object -Last 8
if ($e) { Write-Output "  ERR: $($e -join ' | ')" }

param([string]$Name, [Parameter(ValueFromRemainingArguments=$true)][string[]]$Rest)
$env:SEEMD_DATA_DIR = "K:\seemd\target\seemd-test-data"
$argList = @("--screenshot", "`"K:\seemd\scripts\$Name.png`"") + ($Rest | ForEach-Object { if ($_ -match "\s") { "`"$_`"" } else { $_ } })
$p = Start-Process -FilePath "K:\seemd\target\debug\seemd.exe" -ArgumentList $argList -PassThru -RedirectStandardOutput "K:\seemd\scripts\run.out" -RedirectStandardError "K:\seemd\scripts\run.err"
if (-not $p.WaitForExit(30000)) { $p.Kill(); Write-Output "TIMEOUT $Name" }
$o = Get-Content "K:\seemd\scripts\run.out" -ErrorAction SilentlyContinue | Select-Object -Last 1
Write-Output "$Name => exit=$($p.ExitCode) $o"
$e = Get-Content "K:\seemd\scripts\run.err" -ErrorAction SilentlyContinue | Select-Object -Last 8
if ($e) { Write-Output "  ERR: $($e -join ' | ')" }

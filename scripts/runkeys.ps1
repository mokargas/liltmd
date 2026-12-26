param([string]$Name, [string]$Chars = "", [string]$Keys = "", [Parameter(ValueFromRemainingArguments=$true)][string[]]$Rest)
$env:SEEMD_DATA_DIR = "K:\seemd\target\seemd-test-data"
if ($Chars -ne "") { $env:SEEMD_TYPE = $Chars } else { Remove-Item Env:SEEMD_TYPE -ErrorAction SilentlyContinue }
if ($Keys -ne "") { $env:SEEMD_KEYS = $Keys } else { Remove-Item Env:SEEMD_KEYS -ErrorAction SilentlyContinue }
$shot = "K:\seemd\scripts\$Name.png"
if (Test-Path $shot) { Remove-Item $shot -ErrorAction SilentlyContinue }
$argList = @("--screenshot", "`"$shot`"") + ($Rest | ForEach-Object { if ($_ -match "\s") { "`"$_`"" } else { $_ } })
$p = Start-Process -FilePath "K:\seemd\target\debug\seemd.exe" -ArgumentList $argList -PassThru -RedirectStandardOutput "K:\seemd\scripts\run.out" -RedirectStandardError "K:\seemd\scripts\run.err"
$null = $p.Handle
if (-not $p.WaitForExit(40000)) { $p.Kill(); Write-Output "TIMEOUT $Name" }
$o = Get-Content "K:\seemd\scripts\run.out" -ErrorAction SilentlyContinue | Select-Object -Last 1
$e = Get-Content "K:\seemd\scripts\run.err" -ErrorAction SilentlyContinue | Where-Object { $_ -match "panicked|stack overflow|thread '.*' " } | Select-Object -Last 3
$ok = Test-Path $shot
Write-Output "$Name => exit=$($p.ExitCode) shot=$ok $o"
if ($e) { Write-Output "  PANIC: $($e -join ' | ')" }
Remove-Item Env:SEEMD_TYPE -ErrorAction SilentlyContinue; Remove-Item Env:SEEMD_KEYS -ErrorAction SilentlyContinue

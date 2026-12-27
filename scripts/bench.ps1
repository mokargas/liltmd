# Runs the LiltMD benchmark harness across presets and document sizes.
#
#   pwsh scripts/bench.ps1                 # expects target\release\liltmd.exe
#   pwsh scripts/bench.ps1 -SkipBuild      # reuse an existing release binary
#
# Results are written to scripts/bench-results/<name>.json and printed as JSON.
param(
    [switch]$SkipBuild
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

if (-not $SkipBuild) {
    cargo build --release -p liltmd-app
}
$exe = Join-Path $root "target\release\liltmd.exe"
if (-not (Test-Path $exe)) {
    $exeUnix = Join-Path $root "target/release/liltmd"
    if (Test-Path $exeUnix) { $exe = $exeUnix } else { throw "Release binary not found. Run: cargo build --release -p liltmd-app" }
}

python scripts/gen_bench_docs.py
$data = Join-Path $root "scripts\bench-data"
$outDir = Join-Path $root "scripts\bench-results"
New-Item -ItemType Directory -Force -Path $outDir | Out-Null
$env:LILTMD_DATA_DIR = Join-Path $root "target\liltmd-bench-data"

$runs = @(
    @("large-wysiwyg", "bench-large.md", "wysiwyg"),
    @("large-source",  "bench-large.md", "source"),
    @("large-reading", "bench-large.md", "reading"),
    @("large-split",   "bench-large.md", "split"),
    @("huge-wysiwyg",  "bench-huge.md",  "wysiwyg"),
    @("huge-reading",  "bench-huge.md",  "reading")
)

foreach ($run in $runs) {
    $name = $run[0]
    $doc = Join-Path $data $run[1]
    $out = Join-Path $outDir "$name.json"
    $p = Start-Process -FilePath $exe -ArgumentList @("--bench", "--open", $doc, "--preset", $run[2], "--bench-out", $out) -PassThru -RedirectStandardOutput (Join-Path $outDir "$name.stdout.txt") -RedirectStandardError (Join-Path $outDir "$name.stderr.txt")
    if (-not $p.WaitForExit(120000)) {
        $p.Kill()
        Write-Output "== $name TIMEOUT"
        continue
    }
    Write-Output "== $name ($($run[2]), $($run[1]))"
    if (Test-Path $out) {
        (Get-Content $out -Raw).Trim()
    } else {
        Write-Output "NO REPORT"
        Get-Content (Join-Path $outDir "$name.stderr.txt") -ErrorAction SilentlyContinue | Select-Object -Last 5
    }
}

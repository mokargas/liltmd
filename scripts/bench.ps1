# Runs the LiltMD benchmark harness across presets and document sizes.
#
#   pwsh scripts/bench.ps1                 # expects target\release\liltmd.exe
#   pwsh scripts/bench.ps1 -SkipBuild      # reuse an existing release binary
#
# Results are written to scripts/bench-results/<name>.json and printed as JSON.
param(
    [switch]$SkipBuild,
    [string]$OutDir = (Join-Path $PSScriptRoot 'bench-results')
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

if (-not $SkipBuild) {
    cargo build --locked --release -p liltmd-app
    if ($LASTEXITCODE -ne 0) { throw 'Release build failed' }
}
$exe = Join-Path $root "target\release\liltmd.exe"
if (-not (Test-Path $exe)) {
    $exeUnix = Join-Path $root "target/release/liltmd"
    if (Test-Path $exeUnix) { $exe = $exeUnix } else { throw "Release binary not found. Run: cargo build --release -p liltmd-app" }
}

python scripts/gen_bench_docs.py
if ($LASTEXITCODE -ne 0) { throw 'Benchmark fixture generation failed' }
$data = Join-Path $root "scripts\bench-data"
$outDir = (New-Item -ItemType Directory -Force -Path $OutDir).FullName
$env:LILTMD_DATA_DIR = Join-Path $root "target\liltmd-bench-data"

$runs = @(
    @("large-wysiwyg", "bench-large.md", "wysiwyg"),
    @("large-source",  "bench-large.md", "source"),
    @("large-reading", "bench-large.md", "reading"),
    @("large-split",   "bench-large.md", "split"),
    @("huge-wysiwyg",  "bench-huge.md",  "wysiwyg"),
    @("huge-reading",  "bench-huge.md",  "reading"),
    @("mixed-source",  "bench-mixed.md", "source"),
    @("mixed-default", "bench-mixed.md", "default"),
    @("table-default", "bench-table.md", "default"),
    @("table-reading", "bench-table.md", "reading"),
    @("code-default",  "bench-code.md",  "default"),
    @("code-reading",  "bench-code.md",  "reading"),
    @("medium-source", "bench-medium.md", "source"),
    @("long-line-source", "bench-long-line.md", "source")
)

foreach ($run in $runs) {
    $name = $run[0]
    $doc = Join-Path $data $run[1]
    $out = Join-Path $outDir "$name.json"
    # A timed-out app can exit successfully without producing a report.
    $fresh = Join-Path $outDir "$name.$([guid]::NewGuid()).tmp"
    $p = Start-Process -FilePath $exe -ArgumentList @("--bench", "--open", "`"$doc`"", "--preset", $run[2], "--theme", "light", "--bench-out", "`"$fresh`"") -PassThru -RedirectStandardOutput (Join-Path $outDir "$name.stdout.txt") -RedirectStandardError (Join-Path $outDir "$name.stderr.txt")
    if (-not $p.WaitForExit(120000)) {
        $p.Kill()
        throw "$name timed out"
    }
    Write-Output "== $name ($($run[2]), $($run[1]))"
    if ($p.ExitCode -ne 0 -or !(Test-Path -LiteralPath $fresh)) {
        throw "$name failed (exit $($p.ExitCode)); see $outDir/$name.stderr.txt"
    }
    $json = Get-Content -LiteralPath $fresh -Raw
    $report = $json | ConvertFrom-Json
    if ($report.edit_samples -ne 40 -or $report.document_bytes -ne ((Get-Item -LiteralPath $doc).Length + 40) -or $report.frames -lt 80 -or $report.document_blocks -lt 1) {
        throw "$name incomplete or wrong document: $fresh"
    }
    Move-Item -LiteralPath $fresh -Destination $out -Force
    $json.Trim()
}

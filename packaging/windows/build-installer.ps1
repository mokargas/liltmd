<#
.SYNOPSIS
    Packages LiltMD for Windows: the portable zip archive, plus an Inno Setup
    installer when ISCC.exe is available.

.DESCRIPTION
    Run from the repository root (or anywhere; the script resolves the repo
    root from its own location):

        pwsh packaging/windows/build-installer.ps1

    Requires an existing release binary at target\release\liltmd.exe. Build it
    first with:

        cargo build --release -p liltmd-app

    Outputs are written to dist\:
      * liltmd-0.5.0-windows-x64.zip        portable: exe + docs (always)
      * liltmd-0.5.0-windows-x64-setup.exe  Inno Setup installer (when ISCC.exe
                                           is found, or installed with
                                           -InstallInno)

.PARAMETER Version
    Application version used for output file names and the installer's
    version resource. Defaults to 0.5.0.

.PARAMETER ForceZip
    Skip Inno Setup even if ISCC.exe is installed and build only the portable
    zip.

.PARAMETER InstallInno
    If ISCC.exe is missing, try to install Inno Setup with winget or
    Chocolatey before falling back to the zip-only build.

.EXAMPLE
    pwsh packaging/windows/build-installer.ps1

.EXAMPLE
    pwsh packaging/windows/build-installer.ps1 -ForceZip
#>
[CmdletBinding()]
param(
    [string]$Version = "0.5.0",
    [switch]$ForceZip,
    [switch]$InstallInno
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

function Fail {
    param([Parameter(Mandatory = $true)][string]$Message)
    [Console]::Error.WriteLine("ERROR: $Message")
    exit 1
}

function Find-Iscc {
    $command = Get-Command -Name "ISCC.exe" -ErrorAction SilentlyContinue
    if ($null -ne $command -and $command.Source) {
        return $command.Source
    }

    $candidates = New-Object System.Collections.Generic.List[string]
    if (${env:ProgramFiles(x86)}) {
        $candidates.Add((Join-Path ${env:ProgramFiles(x86)} "Inno Setup 6\ISCC.exe"))
    }
    if ($env:ProgramFiles) {
        $candidates.Add((Join-Path $env:ProgramFiles "Inno Setup 6\ISCC.exe"))
    }
    if ($env:LOCALAPPDATA) {
        $candidates.Add((Join-Path $env:LOCALAPPDATA "Programs\Inno Setup 6\ISCC.exe"))
    }
    $candidates.Add("C:\Program Files (x86)\Inno Setup 6\ISCC.exe")
    $candidates.Add("C:\Program Files\Inno Setup 6\ISCC.exe")

    foreach ($candidate in $candidates) {
        if (Test-Path -LiteralPath $candidate -PathType Leaf) {
            return $candidate
        }
    }
    return $null
}

function Install-InnoSetup {
    Write-Host "ISCC.exe not found; trying to install Inno Setup..."
    if (Get-Command -Name "winget" -ErrorAction SilentlyContinue) {
        & winget install --id JRSoftware.InnoSetup --silent --accept-package-agreements --accept-source-agreements --disable-interactivity 2>&1 | ForEach-Object { Write-Host "  $_" }
    }
    if ($null -eq (Find-Iscc) -and (Get-Command -Name "choco" -ErrorAction SilentlyContinue)) {
        & choco install innosetup -y --no-progress 2>&1 | ForEach-Object { Write-Host "  $_" }
    }
    return (Find-Iscc)
}

function New-PortableZip {
    param(
        [Parameter(Mandatory = $true)][string]$ExePath,
        [Parameter(Mandatory = $true)][string]$RepoRoot,
        [Parameter(Mandatory = $true)][string]$DistDir,
        [Parameter(Mandatory = $true)][string]$Version
    )

    $stageName = "liltmd-$Version-windows-x64"
    $stageDir = Join-Path $DistDir $stageName
    $zipPath = Join-Path $DistDir "$stageName.zip"

    if (Test-Path -LiteralPath $stageDir) {
        Remove-Item -LiteralPath $stageDir -Recurse -Force
    }
    New-Item -ItemType Directory -Force -Path $stageDir | Out-Null
    Copy-Item -LiteralPath $ExePath -Destination (Join-Path $stageDir "liltmd.exe") -Force
    $icon = Join-Path $RepoRoot "assets\icons\liltmd.ico"
    if (Test-Path -LiteralPath $icon -PathType Leaf) {
        Copy-Item -LiteralPath $icon -Destination (Join-Path $stageDir "liltmd.ico") -Force
    }

    foreach ($doc in @("README.md", "LICENSE", "docs\DEPENDENCIES.md")) {
        $source = Join-Path $RepoRoot $doc
        $destination = Join-Path $stageDir $doc
        $parent = Split-Path -Parent $destination
        if (-not (Test-Path -LiteralPath $parent -PathType Container)) {
            New-Item -ItemType Directory -Force -Path $parent | Out-Null
        }
        Copy-Item -LiteralPath $source -Destination $destination -Force
    }
    foreach ($notice in $OflNotices) {
        $source = Join-Path $RepoRoot $notice
        $destination = Join-Path $stageDir $notice
        $parent = Split-Path -Parent $destination
        if (-not (Test-Path -LiteralPath $parent -PathType Container)) {
            New-Item -ItemType Directory -Force -Path $parent | Out-Null
        }
        Copy-Item -LiteralPath $source -Destination $destination -Force
    }

    if (Test-Path -LiteralPath $zipPath) {
        Remove-Item -LiteralPath $zipPath -Force
    }
    Compress-Archive -Path (Join-Path $stageDir "*") -DestinationPath $zipPath -CompressionLevel Optimal
    Remove-Item -LiteralPath $stageDir -Recurse -Force

    if (-not (Test-Path -LiteralPath $zipPath -PathType Leaf)) {
        Fail "Compress-Archive did not produce the expected archive at '$zipPath'."
    }
    return $zipPath
}

# Resolve repository root from this script's location: <root>\packaging\windows\build-installer.ps1
$repoRoot = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot "..\..")).Path
Set-Location -LiteralPath $repoRoot

$exePath = Join-Path $repoRoot "target\release\liltmd.exe"
if (-not (Test-Path -LiteralPath $exePath -PathType Leaf)) {
    Fail ("Release binary not found at '{0}'. Build it first with: cargo build --release -p liltmd-app" -f $exePath)
}

$OflNotices = @(
    "assets\fonts\OFL-FiraSans.txt",
    "assets\fonts\OFL-Geist.txt",
    "assets\fonts\OFL-IBMPlexMono.txt",
    "assets\fonts\OFL-SourceSans3.txt",
    "assets\fonts\OFL-Spectral.txt"
)
foreach ($required in @("docs\DEPENDENCIES.md", "LICENSE", "README.md") + $OflNotices) {
    $path = Join-Path $repoRoot $required
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        Fail "Required package file '$required' is missing."
    }
}

$distDir = Join-Path $repoRoot "dist"
New-Item -ItemType Directory -Force -Path $distDir | Out-Null

# The portable zip is always produced so there is a no-install download even
# when Inno Setup is unavailable.
$zipPath = New-PortableZip -ExePath $exePath -RepoRoot $repoRoot -DistDir $distDir -Version $Version
Write-Host "Portable archive created: $zipPath"

if ($ForceZip) {
    Write-Host "Inno Setup skipped (-ForceZip)."
    Write-Host "Windows packaging complete."
    exit 0
}

$iscc = Find-Iscc
if ($null -eq $iscc -and $InstallInno) {
    $iscc = Install-InnoSetup
}

if ($null -eq $iscc) {
    Write-Warning "Inno Setup (ISCC.exe) was not found in PATH or common install locations; only the portable zip was built. Install Inno Setup 6 (https://jrsoftware.org/isdl.php) or rerun with -InstallInno to build the installer."
    Write-Host "Windows packaging complete (no installer)."
    exit 0
}

$issPath = Join-Path $PSScriptRoot "liltmd.iss"
if (-not (Test-Path -LiteralPath $issPath -PathType Leaf)) {
    Fail "Inno Setup script not found at '$issPath'."
}

Write-Host "Using Inno Setup compiler: $iscc"
& $iscc "/DLiltMDVersion=$Version" $issPath
if ($LASTEXITCODE -ne 0) {
    Fail "Inno Setup failed with exit code $LASTEXITCODE. Check the compiler output above."
}

$installerPath = Join-Path $distDir "liltmd-$Version-windows-x64-setup.exe"
if (-not (Test-Path -LiteralPath $installerPath -PathType Leaf)) {
    Fail "Inno Setup finished but the expected installer was not found at '$installerPath'."
}
Write-Host "Windows installer created: $installerPath"
Write-Host "Windows packaging complete."
exit 0

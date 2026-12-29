# LiltMD Packaging

This document describes how LiltMD is packaged and installed on each platform, what the installers register, and what has actually been verified on this machine versus what CI runs.

## 1. Summary

| Platform | Outputs | Built with | File associations |
| --- | --- | --- | --- |
| Windows | `dist/liltmd-<ver>-windows-x64-setup.exe` (Inno Setup 6), `dist/liltmd-<ver>-windows-x64.zip` (portable, always built) | `packaging/windows/build-installer.ps1` | `.md`, `.markdown`, `.mdown`, `.mkd` → ProgID `LiltMD.Markdown`; Explorer "Open with"; Windows Default Apps (`RegisteredApplications` + `Capabilities`); previous defaults backed up and restored on uninstall |
| macOS | `dist/LiltMD.app`, `dist/liltmd-<ver>-macos-<arch>.zip`, `dist/liltmd-<ver>-macos-<arch>.dmg` | `packaging/macos/bundle.sh` | `CFBundleDocumentTypes` + imported UTI `net.daringfireball.markdown` (md/markdown/mdown/mkd, `text/markdown`), role Editor, rank Default |
| Linux | `dist/liltmd-<ver>-linux-<arch>.tar.gz`, `dist/liltmd_<ver>_<debarch>.deb`, optional `.AppImage` | `packaging/linux/package.sh` | `.desktop` entry with `MimeType=text/markdown;text/x-markdown;`, desktop database and icon cache updated by the `.deb` maintainer scripts; AppStream metainfo |

CI (`.github/workflows/ci.yml`) runs the matching script on `windows-latest`, `macos-latest` and `ubuntu-22.04` after the test job. It uploads the packages, not the staging directories.

### App icons

Windows uses `assets/icons/liltmd.ico`, macOS uses `liltmd.icns`, and Linux installs the sized `liltmd-<size>.png` files. The app embeds `liltmd-256.png` for the window icon, Welcome screen, and About dialog. After changing the artwork, run `python scripts/make_icon.py` before rebuilding the binary and packages.

To check the existing files without rewriting them, run this command from the repository root with Pillow installed:

```bash
python -B -c "from scripts.make_icon import verify_outputs; print(*verify_outputs(), sep='\n')"
```

## 2. Windows

### 2.1 Installer behaviour (`packaging/windows/liltmd.iss`)

- Per-machine install by default (`DefaultDirName={autopf}\LiltMD`, `PrivilegesRequired=admin`) for administrators, with `PrivilegesRequiredOverridesAllowed=dialog commandline`: the wizard or `/CURRENTUSER` allows a per-user install into `%LOCALAPPDATA%\Programs\LiltMD` without elevation.
- Installs `liltmd.exe`, `liltmd.ico`, `LICENSE`, `README.md`, `docs/DEPENDENCIES.md` and the five `assets/fonts/OFL-*.txt` notices. Start Menu shortcut (+ "Uninstall LiltMD"), optional Desktop icon (unchecked by default), optional launch after install.
- `CloseApplications=yes` so an upgrade can replace a running binary; the app itself also protects unsaved documents on close.
- Version resource, icon and `OutputBaseFilename` use `/DLiltMDVersion=<ver>` from the build script.

**File registration**

- **ProgID `LiltMD.Markdown`**: type name "LiltMD Markdown Document" (`FriendlyTypeName` "Markdown Document"), `DefaultIcon` pointing at the installed `liltmd.ico`, `shell=open`, `FriendlyAppName=LiltMD`, `shell\open\command = "<install dir>\liltmd.exe" "%1"`, `EditFlags` (`FTA_OpenIsSafe`, DWORD 65536).
- **Extensions `.md`, `.markdown`, `.mdown`, `.mkd`**: default value → `LiltMD.Markdown`, `Content Type` → `text/markdown`, `OpenWithProgids\LiltMD.Markdown` entry.
- **`Applications\liltmd.exe`**: `FriendlyAppName`, `ApplicationCompany`, `DefaultIcon`, `shell\open\command`, and `SupportedTypes` for the four extensions, so LiltMD appears in Explorer's "Open with" list even before any default is chosen.
- **Default Apps registration**: `Software\LiltMD\Capabilities` (`ApplicationName`, `ApplicationDescription`, `ApplicationIcon`, `FileAssociations` for the four extensions) plus `Software\RegisteredApplications` value `LiltMD = SOFTWARE\LiltMD\Capabilities`, so LiltMD is listed under Settings → Apps → Default apps.
- **Associations are an explicit task**, checked on first install. Setup hides the task if `CanAssociate()` in [liltmd.iss](../packaging/windows/liltmd.iss) finds a legacy association backup in the target registry hive.

**Registry root and uninstall safety**

- Class entries are written with `Root: HKA; Subkey: "Software\Classes\..."` and capabilities with `Root: HKA; Subkey: "Software\..."`, not with `HKCR`. `HKA` deterministically maps to `HKLM` in all-users mode and `HKCU` in per-user mode. Writing to `HKCR` was tried first and rejected: the `HKCR` merged view sends a write to the hive where the key already exists (for example a user's existing `HKCU\Software\Classes\.md`), which made an admin-mode install split keys across both hives and broke uninstall restoration.
- Setup backs up each extension's default and `Content Type` under `Software\LiltMD\AssociationBackup\<ext>` in the target hive. Repairing an installation that still owns the extension keeps the original backup. Uninstall restores the previous handler only if the extension still points to LiltMD, and restores the content type only if it still reads `text/markdown`.
- Skipping the task leaves extension defaults alone. LiltMD still appears in Open with and Default apps.

### 2.2 Build script (`packaging/windows/build-installer.ps1`)

```
pwsh packaging/windows/build-installer.ps1              # zip always + installer when ISCC.exe is found
pwsh packaging/windows/build-installer.ps1 -ForceZip    # portable zip only
pwsh packaging/windows/build-installer.ps1 -InstallInno # try winget/choco to install Inno Setup first
```

- Finds `ISCC.exe` on `PATH`, in `Program Files (x86)\Inno Setup 6`, `Program Files`, or `%LOCALAPPDATA%\Programs`.
- The script builds the portable zip first. It includes the executable, icon, README, LICENSE, `docs/DEPENDENCIES.md` and all five `assets/fonts/OFL-*.txt` notices. Without Inno Setup, local builds stop after the zip with a warning. CI requires both packages.
- Inno Setup 6 was installed on the build machine with Chocolatey (`choco install innosetup`) and the installer compiled successfully (`Successful compile`, output ~8.8 MB).

### 2.3 Windows installer checks

These results describe the earlier 0.1.0 build. The [0.2.0 release](https://github.com/mokargas/liltmd/releases/tag/v0.2.0) includes an installer and a portable ZIP. Producing those packages does not repeat the installation and registry checks below.

| Check | Result |
| --- | --- |
| Compile with Inno Setup 6 (ISCC) | Produced the installer and portable ZIP |
| Per-user silent install (`/CURRENTUSER /VERYSILENT /TASKS=associate /DIR=<temp>`) | Exit 0; files installed; `.md` default, Content Type and `OpenWithProgids` set under `HKCU\Software\Classes`; `LiltMD.Markdown` with icon + open command; `Applications\liltmd.exe` with `FriendlyAppName=LiltMD` and SupportedTypes; `HKCU\Software\LiltMD\Capabilities` + `RegisteredApplications`; backup recorded |
| All-users silent install (elevated, `/VERYSILENT /TASKS=associate /DIR=<temp>`) | Exit 0; all class, Applications, Capabilities and RegisteredApplications entries under `HKLM`; `HKCU\Software\Classes\.md` left untouched; backup under `HKLM\Software\LiltMD\AssociationBackup` |
| Installed binary runs on a `.md` file and reports version | `--version` reported 0.1.0. The installed executable stayed open with a `.md` path. The registered open command quoted both the executable path and `"%1"`. |
| Uninstall (both modes) | Exit 0; ProgID, Applications, Capabilities, RegisteredApplications value and backup keys removed; empty extension keys removed; `.md` default restored to its pre-install value (`Markdown` on this machine); temp install directory removed |
| Association task omitted / uninstall | Registry entries for associations are only written with the task; uninstall removes what was written |
| Installer compiled resource strings | `EditFlags` stored as `REG_DWORD` 65536 (first attempt stored the literal string `dword:00010000`; fixed) |

Not automated here: Explorer actually painting the file icon / showing the "Open with" entry interactively, and Windows 10/11 "Default apps" UI listing (the registry entries it reads are verified). `HKLM\Software\RegisteredApplications` is read by Windows' default-apps UI; the value is removed on uninstall.

## 3. macOS

`bash packaging/macos/bundle.sh [--rebuild] [--no-dmg]`

- Builds `dist/LiltMD.app` with `Contents/MacOS/liltmd`, `Contents/Info.plist`, `Resources/liltmd.icns`, `LICENSE`, `README.md`, `docs/DEPENDENCIES.md`, the five `assets/fonts/OFL-*.txt` notices and `PkgInfo`, failing if a required notice is missing. When `PlistBuddy` is unavailable, the version fallback replaces any `X.Y.Z` value in `Info.plist`.
- `Info.plist`: bundle id `dev.liltmd.LiltMD`, version synced to `LILTMD_VERSION`, minimum macOS 11, high-resolution capable, `CFBundleDocumentTypes` for role Editor handling `net.daringfireball.markdown` (extensions `md`, `markdown`, `mdown`, `mkd`; MIME `text/markdown`, `text/x-markdown`; `LSHandlerRank=Default`), and an imported UTI declaration for `net.daringfireball.markdown` conforming to `public.plain-text`. The earlier draft also listed `public.plain-text` in `LSItemContentTypes`, which would have offered LiltMD for every plain-text file; it was removed.
- Signs with `CODESIGN_IDENTITY` (default `-` for ad-hoc) using `codesign --force --deep --options runtime --sign <id>` when `codesign` exists; if that fails it retries ad-hoc without hardened runtime, and continues unsigned if signing still fails. For public distribution, set a Developer ID, sign, then notarize the DMG (`xcrun notarytool submit … --wait` and `xcrun stapler staple`).
- Produces `dist/liltmd-<ver>-macos-<arch>.zip` (`ditto --keepParent`, or `zip`) and `dist/liltmd-<ver>-macos-<arch>.dmg` (`hdiutil create -format UDZO` with a drag-to-Applications layout: `LiltMD.app` plus an `Applications` symlink). `--no-dmg` or a missing `hdiutil` skips the DMG with a message.

Verified here: `bash -n` syntax check and a run in Git Bash against the release binary with shimmed `ditto`/`codesign`/`hdiutil`/`plutil` exercise the bundle layout, plist version substitution, zip and DMG branches. Not executed on macOS in this environment (no `hdiutil`, `PlistBuddy`, `codesign`); CI `macos-latest` runs the real tools. Gatekeeper on other machines will require a Developer ID-signed and notarized build for double-click launch without the right-click → Open step.

## 4. Linux

`bash packaging/linux/package.sh [--no-deb] [--no-appimage]`

- **Tarball**: `dist/linux/liltmd-<ver>-linux-<arch>/` followed by `dist/liltmd-<ver>-linux-<arch>.tar.gz` with `bin/liltmd`, `share/applications/liltmd.desktop`, `share/metainfo/dev.liltmd.LiltMD.metainfo.xml`, `share/icons/hicolor/{16,24,32,48,64,128,256,512}x…/apps/liltmd.png`, and docs. The shared tree places `README.md` and `LICENSE` in `share/doc/liltmd/`, with `docs/DEPENDENCIES.md` and the five `assets/fonts/OFL-*.txt` notices beneath the same directory, so the tarball, `.deb` and AppImage all include them; packaging fails if a required notice is missing.
- **`.deb`** (when `dpkg-deb` is available; it is present on Ubuntu CI images): `dist/liltmd_<ver>_<amd64|arm64>.deb` built with `dpkg-deb --root-owner-group`. Installs `/usr/bin/liltmd`, the desktop entry, metainfo, all icon sizes and docs; `DEBIAN/control` declares `Section: editors`, dependencies on `libc6 (>= 2.31)`, `libgcc-s1`, `libfontconfig1`, `libgtk-3-0`, `libwayland-client0`, `libxcb1`, `libxkbcommon0` and `Recommends: xdg-utils`; `postinst`/`postrm` refresh the desktop database and icon cache.
- **AppImage** (only when `appimagetool` is already on `PATH`; never downloaded): `AppDir` with `AppRun`, top-level `liltmd.desktop`/`liltmd.png`, the shared tree and metainfo, packaged as `dist/liltmd-<ver>-linux-<arch>.AppImage`.
- `liltmd.desktop`: `Exec=liltmd %F`, `TryExec=liltmd`, `MimeType=text/markdown;text/x-markdown;`, `StartupWMClass=dev.liltmd.LiltMD` (matches the viewport `app_id` set in `main.rs`), text-editor categories/keywords.
- `dev.liltmd.LiltMD.metainfo.xml`: AppStream metadata (id `dev.liltmd.LiltMD`, MIT project license, launchable `liltmd.desktop`, description and release history). It is bundled in the tarball, `.deb` and AppImage; it is not submitted to Flathub or a distro repository.

Verified here: `bash -n`, a run in Git Bash producing the tarball and staging tree (all icon sizes, desktop file, metainfo present), and a run with a shimmed `dpkg-deb` to validate `DEBIAN/control`, maintainer scripts and package layout. Not executed with real `dpkg-deb`, `desktop-file-validate`, `appstreamcli`, `appimagetool` or on a Linux desktop in this environment; CI `ubuntu-22.04` runs the real `dpkg-deb`.

## 5. CI

`.github/workflows/ci.yml` → `build` matrix (job name `Package (<os>)`) after `check` (copy check, release tag check, fmt, clippy `-D warnings`, tests):

- `windows-latest`: installs Inno Setup via Chocolatey (`continue-on-error`), builds the release binary, runs `build-installer.ps1 -InstallInno` (the switch only installs Inno Setup when the compiler is still missing), uploads the zip and installer from `dist/` → `liltmd-windows`.
- `macos-latest`: runs `packaging/macos/bundle.sh`, uploads the app zip and DMG → `liltmd-macos`.
- `ubuntu-22.04`: installs the eframe/wgpu build dependencies, runs `packaging/linux/package.sh`, uploads the tarball, `.deb` and any AppImage from `dist/` → `liltmd-linux`.

Before upload, CI checks the Windows zip and installed files, the macOS zip and mounted disk image, and the Linux tarball and extracted Debian package. `scripts/verify_package.py` checks the executable and compares each notice with the checkout. CI checks the installer, bundle, AppStream and Debian versions against Cargo.

The `licenses` job rejects missing or unreviewed licence expressions and uploads `third-party-licenses.md`.

## 6. Reproducing a release locally

```bash
# Windows (PowerShell, on Windows)
cargo build --release --locked -p liltmd-app
pwsh packaging/windows/build-installer.ps1 -InstallInno

# macOS
cargo build --release --locked -p liltmd-app
LILTMD_VERSION=0.4.0 bash packaging/macos/bundle.sh
# optional: CODESIGN_IDENTITY="Developer ID Application: …" for a real signature

# Linux
cargo build --release --locked -p liltmd-app
bash packaging/linux/package.sh
```

CI passes the Cargo version to Windows with `-Version` and to macOS and Linux with `LILTMD_VERSION`.

## 7. Publish a GitHub release

1. Set `workspace.package.version` in `Cargo.toml` and run `cargo check --workspace` to refresh `Cargo.lock`. Update the Linux AppStream release entry.
2. Add the release notes directly under a dated version heading in [CHANGELOG.md](../CHANGELOG.md), for example `## [0.2.1] - 2027-01-05`. Use `###` for subsections. Keep draft notes out of the repository.
3. Preview the release with `python scripts/release_notes.py 0.2.1`. Commit the changes, push `main`, and check that CI passes.
4. Tag the tested commit with `git tag -a v0.2.1 -m "LiltMD v0.2.1"` and run `git push origin v0.2.1`. Replace `0.2.1` with the actual version throughout.

Only a matching `vX.Y.Z` tag publishes a release. CI checks the notes, runs tests, and builds all three platforms. It publishes the six required packages, `third-party-licenses.md` and `SHA256SUMS`. Rerunning the job can resume an interrupted draft but leaves a published release unchanged.

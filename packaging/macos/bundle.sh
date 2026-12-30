#!/usr/bin/env bash
# Bundle LiltMD as a macOS .app, a distributable zip and a drag-to-Applications
# disk image (.dmg).
#
# Usage (from the repository root):
#   bash packaging/macos/bundle.sh            # uses target/release/liltmd if present, else builds it
#   bash packaging/macos/bundle.sh --rebuild  # forces a fresh release build
#   bash packaging/macos/bundle.sh --no-dmg   # skip the .dmg (hdiutil not available / CI without it)
#
# Environment:
#   LILTMD_VERSION           version string (default 0.5.0)
#   CODESIGN_IDENTITY       "Developer ID Application: ..." for a real signature;
#                           default is an ad-hoc signature (-) so the app runs locally.
#                           For distribution, also notarize with:
#                           xcrun notarytool submit <dmg> --keychain-profile <profile> --wait
#
# Outputs:
#   dist/LiltMD.app
#   dist/liltmd-0.5.0-macos-<arch>.zip
#   dist/liltmd-0.5.0-macos-<arch>.dmg          (when hdiutil is available)
set -euo pipefail

VERSION="${LILTMD_VERSION:-0.5.0}"
APP_NAME="LiltMD"
BIN_NAME="liltmd"
BUNDLE_ID="dev.liltmd.LiltMD"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/../.." && pwd)"
cd "${REPO_ROOT}"

REBUILD=0
MAKE_DMG=1
for arg in "$@"; do
  case "${arg}" in
    --rebuild) REBUILD=1 ;;
    --no-dmg) MAKE_DMG=0 ;;
    -h|--help)
      sed -n '2,20p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    *)
      echo "error: unknown argument '${arg}' (expected --rebuild, --no-dmg or --help)" >&2
      exit 2
      ;;
  esac
done

BIN_PATH="target/release/${BIN_NAME}"

if [[ "${REBUILD}" -eq 1 ]]; then
  rm -f "${BIN_PATH}"
fi

if [[ ! -f "${BIN_PATH}" ]]; then
  echo "==> Building ${BIN_NAME} (release)..."
  cargo build --release -p liltmd-app
fi

if [[ ! -f "${BIN_PATH}" ]]; then
  echo "error: release binary not found at '${BIN_PATH}'." >&2
  echo "       Build it with: cargo build --release -p liltmd-app" >&2
  exit 1
fi

OFL_NOTICES=(
  "assets/fonts/OFL-FiraSans.txt"
  "assets/fonts/OFL-Geist.txt"
  "assets/fonts/OFL-IBMPlexMono.txt"
  "assets/fonts/OFL-SourceSans3.txt"
  "assets/fonts/OFL-Spectral.txt"
)
for required in "packaging/macos/Info.plist" "assets/icons/liltmd.icns" "LICENSE" "README.md" "docs/DEPENDENCIES.md" "${OFL_NOTICES[@]}"; do
  if [[ ! -f "${required}" ]]; then
    echo "error: required file '${required}' is missing." >&2
    exit 1
  fi
done

ARCH="$(uname -m)"
case "${ARCH}" in
  aarch64) ARCH="arm64" ;;
  amd64) ARCH="x64" ;;
esac

DIST_DIR="dist"
APP_DIR="${DIST_DIR}/${APP_NAME}.app"
CONTENTS_DIR="${APP_DIR}/Contents"
ZIP_NAME="${BIN_NAME}-${VERSION}-macos-${ARCH}.zip"
ZIP_PATH="${DIST_DIR}/${ZIP_NAME}"
DMG_NAME="${BIN_NAME}-${VERSION}-macos-${ARCH}.dmg"
DMG_PATH="${DIST_DIR}/${DMG_NAME}"
APP_RESOURCES="${CONTENTS_DIR}/Resources"

echo "==> Assembling ${APP_DIR}"
rm -rf "${APP_DIR}"
mkdir -p "${CONTENTS_DIR}/MacOS" "${APP_RESOURCES}"

cp "${BIN_PATH}" "${CONTENTS_DIR}/MacOS/${BIN_NAME}"
chmod +x "${CONTENTS_DIR}/MacOS/${BIN_NAME}"
cp "packaging/macos/Info.plist" "${CONTENTS_DIR}/Info.plist"
cp "assets/icons/liltmd.icns" "${APP_RESOURCES}/liltmd.icns"
printf 'APPL????' > "${CONTENTS_DIR}/PkgInfo"

# Keep the version in Info.plist in sync with LILTMD_VERSION.
if [[ -x /usr/libexec/PlistBuddy ]]; then
  /usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString ${VERSION}" "${CONTENTS_DIR}/Info.plist"
  /usr/libexec/PlistBuddy -c "Set :CFBundleVersion ${VERSION}" "${CONTENTS_DIR}/Info.plist"
else
  sed -i.bak -E -e "s|<string>[0-9]+\.[0-9]+\.[0-9]+</string>|<string>${VERSION}</string>|g" "${CONTENTS_DIR}/Info.plist"
  rm -f "${CONTENTS_DIR}/Info.plist.bak"
fi

for doc in "README.md" "LICENSE"; do
  cp "${doc}" "${APP_RESOURCES}/${doc}"
done
mkdir -p "${APP_RESOURCES}/docs" "${APP_RESOURCES}/assets/fonts"
cp "docs/DEPENDENCIES.md" "${APP_RESOURCES}/docs/DEPENDENCIES.md"
for notice in "${OFL_NOTICES[@]}"; do
  cp "${notice}" "${APP_RESOURCES}/assets/fonts/$(basename "${notice}")"
done

if command -v plutil >/dev/null 2>&1; then
  plutil -lint "${CONTENTS_DIR}/Info.plist"
fi

SIGN_ID="${CODESIGN_IDENTITY:--}"
if command -v codesign >/dev/null 2>&1; then
  echo "==> Signing ${APP_DIR} (${SIGN_ID})"
  if ! codesign --force --deep --options runtime --sign "${SIGN_ID}" "${APP_DIR}"; then
    echo "warning: codesign failed; continuing with an unsigned bundle." >&2
    codesign --force --deep --sign - "${APP_DIR}" || true
  fi
else
  echo "==> codesign not available; skipping signing."
fi

echo "==> Creating ${ZIP_PATH}"
rm -f "${ZIP_PATH}"
if command -v ditto >/dev/null 2>&1; then
  ditto -c -k --keepParent "${APP_DIR}" "${ZIP_PATH}"
elif command -v zip >/dev/null 2>&1; then
  (cd "${DIST_DIR}" && zip -qry "${ZIP_NAME}" "${APP_NAME}.app")
else
  echo "error: neither 'ditto' nor 'zip' is available to create the archive." >&2
  exit 1
fi

if [[ ! -s "${ZIP_PATH}" ]]; then
  echo "error: archive '${ZIP_PATH}' was not created or is empty." >&2
  exit 1
fi

if [[ "${MAKE_DMG}" -eq 1 ]]; then
  if command -v hdiutil >/dev/null 2>&1; then
    echo "==> Creating ${DMG_PATH}"
    DMG_STAGE="${DIST_DIR}/.dmg-stage"
    rm -rf "${DMG_STAGE}" "${DMG_PATH}"
    mkdir -p "${DMG_STAGE}"
    cp -R "${APP_DIR}" "${DMG_STAGE}/${APP_NAME}.app"
    ln -s /Applications "${DMG_STAGE}/Applications" 2>/dev/null || true
    hdiutil create -volname "${APP_NAME}" -srcfolder "${DMG_STAGE}" -ov -format UDZO "${DMG_PATH}" >/dev/null
    rm -rf "${DMG_STAGE}"
    if [[ ! -s "${DMG_PATH}" ]]; then
      echo "error: disk image '${DMG_PATH}' was not created or is empty." >&2
      exit 1
    fi
  else
    echo "==> hdiutil not available; skipping the .dmg (the zip is still available)."
  fi
fi

echo "macOS bundle complete:"
echo "  app: ${APP_DIR}"
echo "  zip: ${ZIP_PATH}"
if [[ -s "${DMG_PATH}" ]]; then
  echo "  dmg: ${DMG_PATH}"
fi

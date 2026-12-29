#!/usr/bin/env bash
# Package LiltMD for Linux: a relocatable tarball, a Debian package (.deb when
# dpkg-deb is available) and an optional AppImage (when appimagetool is on PATH).
#
# Usage (from the repository root):
#   bash packaging/linux/package.sh
#   bash packaging/linux/package.sh --no-deb        # skip the .deb
#   bash packaging/linux/package.sh --no-appimage   # skip the AppImage
#
# Requires a release binary at target/release/liltmd:
#   cargo build --release -p liltmd-app
#
# Outputs:
#   dist/linux/liltmd-0.4.0-linux-x64/            staged tree
#   dist/liltmd-0.4.0-linux-x64.tar.gz            relocatable tarball
#   dist/liltmd_0.4.0_amd64.deb                   Debian/Ubuntu package (when dpkg-deb is available)
#   dist/liltmd-0.4.0-linux-x64.AppImage          only when appimagetool is on PATH
set -euo pipefail

VERSION="${LILTMD_VERSION:-0.4.0}"
APP_NAME="LiltMD"
BIN_NAME="liltmd"
BUNDLE_ID="dev.liltmd.LiltMD"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/../.." && pwd)"
cd "${REPO_ROOT}"

WANT_DEB=1
WANT_APPIMAGE=1
for arg in "$@"; do
  case "${arg}" in
    --no-deb) WANT_DEB=0 ;;
    --no-appimage) WANT_APPIMAGE=0 ;;
    -h|--help)
      sed -n '2,18p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    *)
      echo "error: unknown argument '${arg}' (expected --no-deb, --no-appimage or --help)" >&2
      exit 2
      ;;
  esac
done

BIN_PATH="target/release/${BIN_NAME}"
if [[ ! -f "${BIN_PATH}" ]]; then
  echo "error: release binary not found at '${BIN_PATH}'." >&2
  echo "       Build it first with: cargo build --release -p liltmd-app" >&2
  exit 1
fi

OFL_NOTICES=(
  "assets/fonts/OFL-FiraSans.txt"
  "assets/fonts/OFL-Geist.txt"
  "assets/fonts/OFL-IBMPlexMono.txt"
  "assets/fonts/OFL-SourceSans3.txt"
  "assets/fonts/OFL-Spectral.txt"
)
for required in "packaging/linux/liltmd.desktop" "packaging/linux/dev.liltmd.LiltMD.metainfo.xml" "assets/icons/liltmd.png" "README.md" "LICENSE" "docs/DEPENDENCIES.md" "${OFL_NOTICES[@]}"; do
  if [[ ! -f "${required}" ]]; then
    echo "error: required file '${required}' is missing." >&2
    exit 1
  fi
done

ICON_SIZES=(16 24 32 48 64 128 256 512)
for size in "${ICON_SIZES[@]}"; do
  if [[ ! -f "assets/icons/liltmd-${size}.png" ]]; then
    echo "error: required icon 'assets/icons/liltmd-${size}.png' is missing." >&2
    exit 1
  fi
done

case "$(uname -m)" in
  x86_64|amd64)  ARCH="x64";   APPIMAGE_ARCH="x86_64"; DEB_ARCH="amd64" ;;
  aarch64|arm64) ARCH="arm64"; APPIMAGE_ARCH="aarch64"; DEB_ARCH="arm64" ;;
  *)
    ARCH="$(uname -m)"
    APPIMAGE_ARCH="${ARCH}"
    DEB_ARCH="${ARCH}"
    ;;
esac

DIST_DIR="dist"
LINUX_DIST="${DIST_DIR}/linux"
STAGE_NAME="${BIN_NAME}-${VERSION}-linux-${ARCH}"
STAGE_DIR="${LINUX_DIST}/${STAGE_NAME}"
TARBALL="${DIST_DIR}/${STAGE_NAME}.tar.gz"

install_shared_tree() {
  # Populate a prefix with the files common to the tarball, the .deb and the AppDir.
  # $1 = destination root (e.g. stage dir or deb staging dir)
  # $2 = install binary into "$1/bin" when 1, otherwise "$1/usr/bin"
  local dest="$1"
  local bin_rel="$2"
  mkdir -p \
    "${dest}/${bin_rel}" \
    "${dest}/share/applications" \
    "${dest}/share/metainfo" \
    "${dest}/share/doc/${BIN_NAME}"
  for size in "${ICON_SIZES[@]}"; do
    mkdir -p "${dest}/share/icons/hicolor/${size}x${size}/apps"
    install -m 644 "assets/icons/liltmd-${size}.png" "${dest}/share/icons/hicolor/${size}x${size}/apps/liltmd.png"
  done
  install -m 644 "packaging/linux/liltmd.desktop" "${dest}/share/applications/liltmd.desktop"
  install -m 644 "packaging/linux/dev.liltmd.LiltMD.metainfo.xml" "${dest}/share/metainfo/${BUNDLE_ID}.metainfo.xml"
  for doc in "README.md" "LICENSE"; do
    install -m 644 "${doc}" "${dest}/share/doc/${BIN_NAME}/${doc}"
  done
  mkdir -p "${dest}/share/doc/${BIN_NAME}/docs" "${dest}/share/doc/${BIN_NAME}/assets/fonts"
  install -m 644 "docs/DEPENDENCIES.md" "${dest}/share/doc/${BIN_NAME}/docs/DEPENDENCIES.md"
  for notice in "${OFL_NOTICES[@]}"; do
    install -m 644 "${notice}" "${dest}/share/doc/${BIN_NAME}/${notice}"
  done
}

# ---------------------------------------------------------------------------
# Relocatable tarball
# ---------------------------------------------------------------------------
echo "==> Staging ${STAGE_DIR}"
rm -rf "${STAGE_DIR}"
install_shared_tree "${STAGE_DIR}" "bin"
install -m 755 "${BIN_PATH}" "${STAGE_DIR}/bin/${BIN_NAME}"

if command -v desktop-file-validate >/dev/null 2>&1; then
  desktop-file-validate "${STAGE_DIR}/share/applications/liltmd.desktop"
fi
if command -v appstreamcli >/dev/null 2>&1; then
  appstreamcli validate --no-net "${STAGE_DIR}/share/metainfo/${BUNDLE_ID}.metainfo.xml" || true
fi

echo "==> Creating ${TARBALL}"
rm -f "${TARBALL}"
tar -C "${LINUX_DIST}" -czf "${TARBALL}" "${STAGE_NAME}"
if [[ ! -s "${TARBALL}" ]]; then
  echo "error: tarball '${TARBALL}' was not created or is empty." >&2
  exit 1
fi

# ---------------------------------------------------------------------------
# Debian package (.deb)
# ---------------------------------------------------------------------------
DEB_PATH="${DIST_DIR}/liltmd_${VERSION}_${DEB_ARCH}.deb"
if [[ "${WANT_DEB}" -eq 1 ]]; then
  if command -v dpkg-deb >/dev/null 2>&1; then
    echo "==> Building ${DEB_PATH}"
    DEB_ROOT="${LINUX_DIST}/deb-root"
    rm -rf "${DEB_ROOT}" "${DEB_PATH}"
    mkdir -p "${DEB_ROOT}/DEBIAN"
    install_shared_tree "${DEB_ROOT}/usr" "bin"
    install -m 755 "${BIN_PATH}" "${DEB_ROOT}/usr/bin/${BIN_NAME}"

    cat > "${DEB_ROOT}/DEBIAN/control" <<EOF
Package: ${BIN_NAME}
Version: ${VERSION}
Section: editors
Priority: optional
Architecture: ${DEB_ARCH}
Maintainer: LiltMD Contributors <mokargas@users.noreply.github.com>
Installed-Size: $(du -sk "${DEB_ROOT}/usr" | cut -f1)
Depends: libc6 (>= 2.31), libgcc-s1, libfontconfig1, libgtk-3-0, libwayland-client0, libxcb1, libxkbcommon0
Recommends: xdg-utils
Description: Native, GPU-accelerated Markdown editor and viewer
 LiltMD combines a syntax-highlighted Markdown source editor, an inline WYSIWYG
 editor and a fully rendered preview in one dockable workspace, all operating on
 a single source-preserving document.
 .
 Supports CommonMark and GitHub Flavored Markdown, footnotes, YAML front matter,
 math and Mermaid diagrams, with built-in and custom themes.
EOF

    cat > "${DEB_ROOT}/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database -q /usr/share/applications || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true
fi
exit 0
EOF
    cp "${DEB_ROOT}/DEBIAN/postinst" "${DEB_ROOT}/DEBIAN/postrm"
    chmod 755 "${DEB_ROOT}/DEBIAN/postinst" "${DEB_ROOT}/DEBIAN/postrm"

    dpkg-deb --root-owner-group --build "${DEB_ROOT}" "${DEB_PATH}" >/dev/null
    rm -rf "${DEB_ROOT}"
    if [[ ! -s "${DEB_PATH}" ]]; then
      echo "error: Debian package '${DEB_PATH}' was not created or is empty." >&2
      exit 1
    fi
  else
    echo "==> dpkg-deb not found; skipping the .deb (tarball is still available)."
  fi
fi

# ---------------------------------------------------------------------------
# Optional AppImage, only when appimagetool is already installed (never downloaded).
# ---------------------------------------------------------------------------
if [[ "${WANT_APPIMAGE}" -eq 1 ]] && command -v appimagetool >/dev/null 2>&1; then
  APPDIR="${LINUX_DIST}/${APP_NAME}.AppDir"
  APPIMAGE="${DIST_DIR}/${STAGE_NAME}.AppImage"
  echo "==> Building AppImage with $(command -v appimagetool)"
  rm -rf "${APPDIR}" "${APPIMAGE}"
  mkdir -p "${APPDIR}/usr/bin" "${APPDIR}/usr/share"
  install_shared_tree "${APPDIR}/usr" "bin"
  install -m 755 "${BIN_PATH}" "${APPDIR}/usr/bin/${BIN_NAME}"
  # AppDir expects the top-level desktop file and icon as well.
  install -m 644 "packaging/linux/liltmd.desktop" "${APPDIR}/liltmd.desktop"
  install -m 644 "assets/icons/liltmd.png" "${APPDIR}/liltmd.png"
  mkdir -p "${APPDIR}/usr/share/metainfo"
  install -m 644 "packaging/linux/dev.liltmd.LiltMD.metainfo.xml" "${APPDIR}/usr/share/metainfo/${BUNDLE_ID}.metainfo.xml"

  cat > "${APPDIR}/AppRun" <<'APPRUN'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
exec "${HERE}/usr/bin/liltmd" "$@"
APPRUN
  chmod +x "${APPDIR}/AppRun"

  if ARCH="${APPIMAGE_ARCH}" appimagetool "${APPDIR}" "${APPIMAGE}"; then
    echo "  appimage: ${APPIMAGE}"
  else
    echo "warning: appimagetool failed; continuing without an AppImage." >&2
    rm -f "${APPIMAGE}"
  fi
  rm -rf "${APPDIR}"
elif [[ "${WANT_APPIMAGE}" -eq 1 ]]; then
  echo "==> appimagetool not found on PATH; skipping AppImage (tarball is still available)."
fi

echo "Linux packaging complete:"
echo "  stage:   ${STAGE_DIR}"
echo "  tarball: ${TARBALL}"
if [[ -s "${DEB_PATH}" ]]; then
  echo "  deb:     ${DEB_PATH}"
fi

"""Verify unpacked release contents against the checkout on the build runner."""

import argparse
import filecmp
from pathlib import Path
import plistlib
import xml.etree.ElementTree as ET


def verify(platform, version, root):
    if platform == "macos":
        contents = root / "LiltMD.app/Contents"
        info = plistlib.loads((contents / "Info.plist").read_bytes())
        for key in ("CFBundleVersion", "CFBundleShortVersionString"):
            if info.get(key) != version:
                raise SystemExit(f"{contents}: expected {key} {version}, got {info.get(key)}")
        binary = contents / "MacOS/liltmd"
        docs = contents / "Resources"
    elif platform == "linux":
        xml = root / "share/metainfo/dev.liltmd.LiltMD.metainfo.xml"
        latest = ET.parse(xml).find("releases/release")
        if latest is None or latest.get("version") != version:
            raise SystemExit(f"{xml}: expected first release {version}")
        binary = root / "bin/liltmd"
        docs = root / "share/doc/liltmd"
    else:
        binary = root / "liltmd.exe"
        docs = root

    if not binary.is_file() or not binary.stat().st_size:
        raise SystemExit(f"Missing or empty executable: {binary}")
    # macOS signs the bundled copy after Cargo builds it.
    if platform != "macos" and not filecmp.cmp(binary, Path("target/release") / binary.name, shallow=False):
        raise SystemExit(f"Packaged executable differs from the release build: {binary}")
    for notice in [Path("LICENSE"), Path("docs/DEPENDENCIES.md"), *Path("assets/fonts").glob("OFL-*.txt")]:
        if not notice.stat().st_size or not (docs / notice).is_file() or not filecmp.cmp(notice, docs / notice, shallow=False):
            raise SystemExit(f"Missing, empty or changed notice: {docs / notice}")
    print(f"Verified {platform} {version} package contents: {root}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("platform", choices=["windows", "macos", "linux"])
    parser.add_argument("version")
    parser.add_argument("roots", type=Path, nargs="+")
    args = parser.parse_args()
    for directory in args.roots:
        verify(args.platform, args.version, directory)

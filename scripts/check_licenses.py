"""Check complete Cargo license expressions and emit a Markdown inventory."""

import json
import sys
from collections import Counter

# Keep alternatives intact. For example, self_cell permits Apache-2.0, not just GPL.
# Review new expressions against docs/DEPENDENCIES.md before adding them here.
REVIEWED = {
    "0BSD OR MIT OR Apache-2.0",
    "Apache-2.0",
    "Apache-2.0 AND ISC",
    "Apache-2.0 AND MIT",
    "Apache-2.0 OR GPL-2.0-only",
    "Apache-2.0 OR ISC OR MIT",
    "Apache-2.0 OR MIT",
    "Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT",
    "Apache-2.0/MIT",
    "Apache-2.0 / MIT",
    "BSD-2-Clause",
    "BSD-2-Clause OR Apache-2.0 OR MIT",
    "BSD-3-Clause",
    "BSD-3-Clause OR Apache-2.0",
    "BSD-3-Clause OR MIT OR Apache-2.0",
    "BSL-1.0",
    "CC0-1.0 OR MIT-0 OR Apache-2.0",
    "CDLA-Permissive-2.0",
    "ISC",
    "ISC AND (Apache-2.0 OR ISC)",
    "ISC AND (Apache-2.0 OR ISC) AND Apache-2.0 AND MIT AND BSD-3-Clause "
    "AND (Apache-2.0 OR ISC OR MIT) AND (Apache-2.0 OR ISC OR MIT-0)",
    "MIT",
    "MIT OR Apache-2.0",
    "MIT OR Apache-2.0 OR LGPL-2.1-or-later",
    "MIT OR Apache-2.0 OR Zlib",
    "MIT OR Zlib OR Apache-2.0",
    "MIT/Apache-2.0",
    "MIT / Apache-2.0",
    "(MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0",
    "(MIT OR Apache-2.0) AND Unicode-3.0",
    "(MIT OR Apache-2.0) AND Unicode-DFS-2016",
    "MPL-2.0",
    "Unicode-3.0",
    "Unlicense OR MIT",
    "Unlicense/MIT",
    "Zlib",
    "Zlib OR Apache-2.0 OR MIT",
}


def main():
    metadata = json.load(sys.stdin.buffer)
    packages = sorted(metadata["packages"], key=lambda p: (p["name"].lower(), p["version"]))
    issues = [
        f"{p['name']} {p['version']}: {p.get('license') or 'UNKNOWN'}"
        for p in packages if p.get("license") not in REVIEWED
    ]
    if issues:
        sys.exit("Missing or unreviewed license expressions:\n" + "\n".join(issues))

    print("# Third-party license summary\n")
    print("Generated with `cargo metadata --locked --format-version 1`.\n")
    print(f"Resolved packages: {len(packages)}, including {len(metadata['workspace_members'])} workspace crates.")
    print("\n## License counts\n\n| License expression | Packages |\n| --- | ---: |")
    for expression, count in Counter(p["license"] for p in packages).most_common():
        print(f"| {expression} | {count} |")
    print("\n## Packages\n\n| Package | Version | License |\n| --- | --- | --- |")
    for p in packages:
        print(f"| {p['name']} | {p['version']} | {p['license']} |")


if __name__ == "__main__":
    main()

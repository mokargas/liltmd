"""Print one version's GitHub release notes from CHANGELOG.md."""

import re
import sys
from pathlib import Path


def release_notes(changelog, version):
    sections = re.split(r"^## ", changelog, flags=re.MULTILINE)[1:]
    entries = [section.partition("\n")[2].strip() for section in sections
               if section.startswith(f"[{version}] - ")]
    if len(entries) != 1 or not entries[0]:
        raise ValueError(f"Expected one nonempty '## [{version}] - YYYY-MM-DD' section")
    return entries[0]


if __name__ == "__main__":
    try:
        print(release_notes(Path("CHANGELOG.md").read_text(encoding="utf-8"), sys.argv[1]))
    except ValueError as error:
        sys.exit(str(error))

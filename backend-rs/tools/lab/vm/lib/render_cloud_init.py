#!/usr/bin/env python3
"""Replace @TOKEN@ placeholders in a cloud-init template.

Usage: render_cloud_init.py <template> <output> KEY=VALUE [KEY=VALUE ...]
"""

from __future__ import annotations

import os
import re
import sys


def main(argv: list[str]) -> int:
    if len(argv) < 3:
        print(__doc__, file=sys.stderr)
        return 2
    template_path, output_path = argv[1], argv[2]
    values: dict[str, str] = {}
    for pair in argv[3:]:
        if "=" not in pair:
            print(f"invalid KEY=VALUE pair: {pair}", file=sys.stderr)
            return 2
        key, value = pair.split("=", 1)
        values[key] = value
    with open(template_path, encoding="utf-8") as handle:
        text = handle.read()
    for key, value in values.items():
        text = text.replace(f"@{key}@", value)
    missing = sorted(set(re.findall(r"@([A-Z][A-Z0-9_]*)@", text)))
    if missing:
        print(f"unreplaced tokens in {template_path}: {', '.join(missing)}", file=sys.stderr)
        return 1
    os.makedirs(os.path.dirname(output_path), exist_ok=True)
    with open(output_path, "w", encoding="utf-8", newline="\n") as handle:
        handle.write(text)
    os.chmod(output_path, 0o600)
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))

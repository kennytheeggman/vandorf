#!/usr/bin/env python3
"""Sets the crate's version in rs/Cargo.toml and rs/Cargo.lock.

    stamp.py <version>

release-pr.yml commits what this changes to dev, before the merge. release.yml
runs it again for the build, in case the merge didn't wait for that.
"""

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]


def stamp(text, version):
    new, n = re.subn(r'(?m)^(name = "vcc"\nversion = ")[^"]*"', rf'\g<1>{version}"', text)
    if n != 1:
        raise ValueError(f"expected the vcc package's version once, found it {n} times")
    return new


if __name__ == "__main__":
    for name in ("Cargo.toml", "Cargo.lock"):
        path = ROOT / "rs" / name
        path.write_bytes(stamp(path.read_text(encoding="utf-8"), sys.argv[1]).encode())

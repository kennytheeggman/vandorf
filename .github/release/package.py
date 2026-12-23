#!/usr/bin/env python3
"""Packs the built executables into a release's archives, with SHA256SUMS.

    package.py <version> <bins> <out>

<bins> has a directory per target below, with its executables. Each archive
is one directory, named as the archive is, with the executables, LICENSE and
README.md. A missing executable is an error: a release has all of them.
"""

import hashlib
import io
import pathlib
import sys
import tarfile
import time
import zipfile

ROOT = pathlib.Path(__file__).resolve().parents[2]
BINS = ["vcc", "ide", "grove"]
TARGETS = {
    "aarch64-apple-darwin": "tar.gz",
    "aarch64-unknown-linux-musl": "tar.gz",
    "universal-apple-darwin": "tar.gz",
    "x86_64-apple-darwin": "tar.gz",
    "x86_64-unknown-linux-musl": "tar.gz",
    "aarch64-pc-windows-msvc": "zip",
    "x86_64-pc-windows-gnu": "zip",
}


def pack_tar(path, top, files, now):
    with tarfile.open(path, "w:gz") as tar:
        entry = tarfile.TarInfo(top)
        entry.type, entry.mode, entry.mtime = tarfile.DIRTYPE, 0o755, now
        tar.addfile(entry)
        for name, data, mode in files:
            entry = tarfile.TarInfo(f"{top}/{name}")
            entry.size, entry.mode, entry.mtime = len(data), mode, now
            tar.addfile(entry, io.BytesIO(data))


def pack_zip(path, top, files, now):
    date = time.gmtime(now)[:6]
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as z:
        entry = zipfile.ZipInfo(f"{top}/", date)
        entry.create_system, entry.external_attr = 3, (0o40755 << 16) | 0x10
        z.writestr(entry, b"")
        for name, data, mode in files:
            entry = zipfile.ZipInfo(f"{top}/{name}", date)
            entry.create_system, entry.external_attr = 3, (0o100000 | mode) << 16
            entry.compress_type = zipfile.ZIP_DEFLATED
            z.writestr(entry, data)


def package(version, bins, out):
    missing = []
    for target, kind in TARGETS.items():
        exe = ".exe" if kind == "zip" else ""
        missing += [str(p) for b in BINS if not (p := bins / target / (b + exe)).is_file()]
    if missing:
        sys.exit("package: missing " + ", ".join(missing))
    out.mkdir(parents=True, exist_ok=True)
    now, sums = int(time.time()), ""
    for target, kind in TARGETS.items():
        exe = ".exe" if kind == "zip" else ""
        files = [(b + exe, (bins / target / (b + exe)).read_bytes(), 0o755) for b in BINS]
        files += [(n, (ROOT / n).read_bytes(), 0o644) for n in ("LICENSE", "README.md")]
        top = f"vcc-{version}-{target}"
        path = out / f"{top}.{kind}"
        (pack_zip if kind == "zip" else pack_tar)(path, top, files, now)
        sums += f"{hashlib.sha256(path.read_bytes()).hexdigest()}  {path.name}\n"
        print(path)
    (out / "SHA256SUMS").write_bytes(sums.encode())


if __name__ == "__main__":
    package(sys.argv[1], pathlib.Path(sys.argv[2]), pathlib.Path(sys.argv[3]))

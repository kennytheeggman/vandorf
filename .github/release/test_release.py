"""python3 -m unittest discover -s .github/release"""

import contextlib
import hashlib
import io
import os
import pathlib
import subprocess
import sys
import tarfile
import tempfile
import unittest
import zipfile

import package
import stamp
from version import Refused, decide

HERE = pathlib.Path(__file__).resolve().parent
TAGS = ["v0.1.0", "v0.2.0", "v1.0.0", "v1.1.0", "vnext", "v9-old"]


class Decide(unittest.TestCase):
    def version(self, title, tags=TAGS, head=()):
        return decide(title, tags, head)

    def test_default_bumps_minor(self):
        self.assertEqual(self.version("dev -> main"), ((1, 2, 0), (1, 1, 0)))
        self.assertEqual(self.version("", ["v1.9.3", "v1.10.1"])[0], (1, 11, 0))
        self.assertEqual(self.version("", []), ((0, 1, 0), None))

    def test_title_picks_the_version(self):
        for title, want in {
            "dev -> main v2.0.0": (2, 0, 0),
            "dev -> main v1.1.1": (1, 1, 1),
            "v1.3.0-beta: grove": (1, 3, 0),
            "Release v1.2.0.": (1, 2, 0),
            "v1.2.0 (v1.2.0-beta)": (1, 2, 0),
        }.items():
            with self.subTest(title):
                self.assertEqual(self.version(title)[0], want)

    def test_refusals(self):
        for title in ["v1.1.0", "v1.0.9", "v0.9.0", "v2", "v1.2", "release 1.2.0", "v1.2.0-rc.1",
                      "v1.2.0 or v2.0.0", "v1.02.0", "v1.2.0.1", "V1.2.0"]:
            with self.subTest(title):
                self.assertRaises(Refused, self.version, "dev -> main " + title)

    def test_other_numbers_are_not_versions(self):
        for title in ["fix #12 and 3.5 more", "ipv4 support", "dev->main 2026-12-22"]:
            with self.subTest(title):
                self.assertEqual(self.version(title)[0], (1, 2, 0))

    def test_a_tagged_commit_keeps_its_version(self):
        self.assertEqual(self.version("dev -> main v3.0.0", head=["v1.1.0"]), ((1, 1, 0), (1, 0, 0)))
        self.assertEqual(self.version("", head=["v1.0.0", "other"]), ((1, 0, 0), (0, 2, 0)))


class CommandLine(unittest.TestCase):
    """version.py on a repository: dev merged to main, released, and again."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.repo = tmp.name
        self.git("init", "-q", "-b", "main")
        self.commit("one")
        self.git("tag", "v1.1.0")

    def git(self, *args):
        subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@localhost", "-c", "commit.gpgsign=false",
                        *args], cwd=self.repo, check=True, capture_output=True)

    def commit(self, subject):
        self.git("commit", "-q", "--allow-empty", "-m", subject)

    def run_version(self, *args):
        env = {**os.environ, "STAGE": "beta"}
        return subprocess.run([sys.executable, str(HERE / "version.py"), *args], cwd=self.repo, env=env,
                              capture_output=True, text=True)

    def test_release_then_rerun_then_stale(self):
        self.commit("two")
        first = self.run_version("--title", "dev -> main")
        self.assertEqual(first.stdout, "version=1.2.0\ntag=v1.2.0\nprevious=v1.1.0\n")
        self.git("tag", "v1.2.0")
        self.assertEqual(self.run_version("--title", "dev -> main").stdout, first.stdout)
        # An older, unreleased commit whose run is rerun after v1.2.0.
        self.git("checkout", "-q", "-b", "side", "v1.1.0")
        self.commit("stale")
        stale = self.run_version()
        self.assertEqual((stale.returncode, stale.stdout), (1, ""))
        self.assertIn("doesn't contain v1.2.0", stale.stderr)
        self.assertIn("version=1.3.0", self.run_version("--dry-run").stdout)

    def test_a_title_is_only_text(self):
        self.commit("two")
        r = self.run_version("--title", "$(touch pwned) `touch pwned`; v1.4.0\"'")
        self.assertIn("version=1.4.0", r.stdout)
        self.assertFalse((pathlib.Path(self.repo) / "pwned").exists())


class Files(unittest.TestCase):
    def test_stamp(self):
        for name in ("Cargo.toml", "Cargo.lock"):
            text = (package.ROOT / "rs" / name).read_text(encoding="utf-8")
            new = stamp.stamp(text, "7.8.9")
            self.assertIn('name = "vcc"\nversion = "7.8.9"\n', new)
            self.assertEqual(sum(a != b for a, b in zip(text.splitlines(), new.splitlines())), 1)
        self.assertRaises(ValueError, stamp.stamp, "", "1.0.0")

    def test_package(self):
        with tempfile.TemporaryDirectory() as tmp, contextlib.redirect_stdout(io.StringIO()):
            bins, out = pathlib.Path(tmp, "bins"), pathlib.Path(tmp, "out")
            for target, kind in package.TARGETS.items():
                (bins / target).mkdir(parents=True)
                for b in package.BINS:
                    (bins / target / (b + (".exe" if kind == "zip" else ""))).write_bytes(target.encode())
            package.package("1.2.0", bins, out)
            sums = dict(reversed(line.split("  ")) for line in (out / "SHA256SUMS").read_text().splitlines())
            self.assertEqual(set(sums), {p.name for p in out.iterdir()} - {"SHA256SUMS"})
            for name, digest in sums.items():
                self.assertEqual(hashlib.sha256((out / name).read_bytes()).hexdigest(), digest)
            top = "vcc-1.2.0-x86_64-unknown-linux-musl"
            with tarfile.open(out / f"{top}.tar.gz") as tar:
                modes = {m.name: m.mode for m in tar}
            self.assertEqual(modes, {top: 0o755, f"{top}/vcc": 0o755, f"{top}/ide": 0o755, f"{top}/grove": 0o755,
                                     f"{top}/LICENSE": 0o644, f"{top}/README.md": 0o644})
            top = "vcc-1.2.0-x86_64-pc-windows-gnu"
            with zipfile.ZipFile(out / f"{top}.zip") as z:
                self.assertEqual(z.namelist(), [f"{top}/"] + [
                    f"{top}/{n}" for n in ("vcc.exe", "ide.exe", "grove.exe", "LICENSE", "README.md")])
            (bins / "universal-apple-darwin" / "grove").unlink()
            with self.assertRaises(SystemExit):
                package.package("1.2.0", bins, out)


if __name__ == "__main__":
    unittest.main()

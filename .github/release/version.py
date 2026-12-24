#!/usr/bin/env python3
"""Works out the version of the release a commit on main makes.

    version.py [--title <release PR's title>] [--head <commit>] [--dry-run]

Prints version=, tag= and previous= lines (previous is the release before, or
empty), as $GITHUB_OUTPUT takes them. The rule, documented in
docs/releasing.md:

- A commit that already has a version tag keeps that version.
- Otherwise, a vX.Y.Z in the title is the version. It must be greater than
  every version tagged so far.
- Otherwise, it's the highest tagged version with its minor bumped.

It refuses a title it can't be sure of, and a commit that doesn't contain the
highest tagged one (an old run, rerun after a newer release). --dry-run
skips that last check: dev doesn't contain main's merge commits.
"""

import argparse
import os
import re
import subprocess
import sys

NUM = r"(0|[1-9]\d*)"
TAG = re.compile(rf"v{NUM}\.{NUM}\.{NUM}")
# What looks like a version in a title: v and a digit, or three numbers.
LIKE = re.compile(r"(?<![\w.])(?:v\d[\w.+-]*|\d+\.\d+\.\d+[\w.+-]*)", re.I)


class Refused(Exception):
    pass


def parse(tag):
    m = TAG.fullmatch(tag)
    return tuple(map(int, m.groups())) if m else None


def show(version):
    return ".".join(map(str, version))


def from_title(title, stage):
    """The version a title asks for, or None."""
    found = set()
    for word in LIKE.findall(title):
        word = word.rstrip(".-+")
        # Release names carry the stage (v1.1.0-beta), tags don't.
        version = parse(word.removesuffix(f"-{stage}"))
        if not version:
            raise Refused(f"{word!r} in the title isn't a version like v1.2.3")
        found.add(version)
    if len(found) > 1:
        raise Refused("the title has more than one version: " + ", ".join(map(show, sorted(found))))
    return found.pop() if found else None


def decide(title, tags, head_tags, stage="beta"):
    """(version, previous) from the title, every tag, and the commit's own."""
    versions = sorted(v for v in map(parse, tags) if v)
    own = [v for v in map(parse, head_tags) if v]
    if own:
        version = max(own)
        return version, max((v for v in versions if v < version), default=None)
    last = versions[-1] if versions else None
    version = from_title(title, stage)
    if version is None:
        major, minor, _ = last or (0, 0, 0)
        version = (major, minor + 1, 0)
    elif last and version <= last:
        raise Refused(f"the title asks for v{show(version)}, which isn't greater than the last release, v{show(last)}")
    return version, last


def git(*args):
    return subprocess.run(["git", *args], check=True, capture_output=True, text=True).stdout.split()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--title", default="")
    ap.add_argument("--head", default="HEAD")
    ap.add_argument("--dry-run", action="store_true")
    args = ap.parse_args()
    head_tags = git("tag", "--points-at", args.head)
    tags = git("tag", "--list", "v*")
    try:
        version, previous = decide(args.title, tags, head_tags, os.environ.get("STAGE", "beta"))
        if previous and not args.dry_run and not any(map(parse, head_tags)):
            tag = f"v{show(previous)}"
            if subprocess.run(["git", "merge-base", "--is-ancestor", tag, args.head]).returncode:
                raise Refused(f"{args.head} doesn't contain {tag}, the last release: is this an old run?")
    except Refused as e:
        sys.exit(f"version: {e} (edit the pull request's title and rerun all jobs; see docs/releasing.md)")
    print(f"version={show(version)}")
    print(f"tag=v{show(version)}")
    print(f"previous={f'v{show(previous)}' if previous else ''}")


if __name__ == "__main__":
    main()

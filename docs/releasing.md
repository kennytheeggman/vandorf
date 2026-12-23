# Releasing

Merging `dev` into `main` makes a release. The
[`release`](../.github/workflows/release.yml) workflow checks the
[bootstrap](bootstrapping.md), builds `vcc`, `ide` and `grove` for every
target, tags the merge commit and publishes a GitHub release with the
archives. Nothing is tagged or published unless every step before it
succeeded.

## The version

It comes from the release pull request's title and the tags so far:

| Title | After v1.1.0 |
|---|---|
| no version: `dev -> main` | the next minor, v1.2.0 |
| a `vX.Y.Z`: `dev -> main v2.0.0`, `dev -> main v1.1.1` | that version |

So a major or a patch release needs its version in the title. The version
must be greater than every one tagged. A title that isn't clear is refused
rather than guessed at: two versions, a partial one (`v2`), one without its
`v` (`1.2.0`), or a suffix other than the stage's (`v1.2.0-rc.1`). To fix a
refused one, edit the merged pull request's title and rerun all the
workflow's jobs.

`rs/Cargo.toml` and `Cargo.lock` are bumped for you. While the release pull
request is open, the [`release-pr`](../.github/workflows/release-pr.yml)
workflow commits its version to `dev` (`release: version 1.2.0`), and again
if you change the title, so the tagged source has it. It also fails there on
a title that would be refused after the merge. Wait for it before merging:
if you don't, the executables still get the right version, since the release
build sets it too, but the source keeps the old one. The version in
`rs/Cargo.toml` never decides the release's.

It reports on `dev`'s last commit as the `release version` status, which a
ruleset on `main` can require, so that nothing merges before it.

The tag is `v1.2.0`; the release's name adds the stage, `v1.2.0-beta`. The
stage is `STAGE` at the top of the workflow (and in `release-pr`). `alpha` also marks the release
a prerelease.

The notes are the first paragraph of the pull request's description, then
GitHub's list of what changed.

## What's in it

`vcc-<version>-<target>`, `.tar.gz` or (on Windows) `.zip`, each a directory
with the three executables, `LICENSE` and `README.md`; and `SHA256SUMS`.

| Target | Built on |
|---|---|
| `aarch64-apple-darwin`, `x86_64-apple-darwin`, `universal-apple-darwin` | macOS |
| `aarch64-unknown-linux-musl`, `x86_64-unknown-linux-musl` | Linux |
| `aarch64-pc-windows-msvc` | Windows |
| `x86_64-pc-windows-gnu` | Linux, with MinGW |

Each is run on its own system before anything is published: vcc checks this
repository, and the servers serve their pages.

## A dry run

Run the workflow by hand, on any branch that has it: from the Actions tab, or

```
gh workflow run release.yml --ref dev -f title='dev -> main v2.0.0'
```

It does everything but tag and publish; the archives are the run's `release`
artifact. `title` stands in for the pull request's, and can be left out.

## When it fails

Rerun it. A commit that's released already does nothing, and one that's
tagged but not released keeps its tag's version. An old run is refused once
a newer version is out. A run stopped while uploading can leave a draft
release, without a tag: delete it on GitHub.

The scripts are in `.github/release`, and run locally:

```
python3 -m unittest discover -s .github/release
python3 .github/release/version.py --dry-run --title 'dev -> main'
```

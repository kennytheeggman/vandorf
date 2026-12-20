#!/bin/sh
# Builds vcc for the checked-out commit, from a fresh clone, by walking the
# chain of compilers below: the reference (hand-written Rust, built with
# cargo) builds the first vcc, and each vcc builds the next commit's.
#
#   ./bootstrap.sh                 vcc for the checked-out commit, in rs/target/debug/vcc
#   ./bootstrap.sh --from <vcc>    start from a vcc you already have, skipping the chain
#   ./bootstrap.sh --verify        also check the fixed point (vcc rebuilds itself identically)
#   ./bootstrap.sh --force         run even with uncommitted changes in src/ or rs/
#
# Each step builds in a temporary worktree, removed on exit. The compilers it
# builds are cached by commit in ${XDG_CACHE_HOME:-~/.cache}/vandorf/bootstrap/<sha>/vcc,
# so later runs only build what's new. Only the final build touches the
# working tree. See docs/bootstrapping.md.

set -eu

# The chain: each row is a compiler and the commit it builds, in order; the
# vcc a row builds is the next row's compiler. "cargo" is `cargo build
# --release` of the reference, which is still in the commit it builds.
#
# The vcc of the last row whose commit is an ancestor of the checked-out
# commit builds it. A commit that src/ can only be built from by a newer compiler (it uses
# a language feature added after the last row's commit) adds a row here: the
# commit that added the feature, built by the row before it. (The rows are in
# single quotes: no apostrophes in their comments.)
CHAIN='
cargo    caf0938   # the reference: the last commit with it
caf0938  ce82afb   # the reference builds vcc up to ce82afb, still in the old proc form
ce82afb  9df0c57   # vcc@ce82afb builds every commit up to 9df0c57
9df0c57  679ffcc   # adds the cli field of [http] servers, which 75bcd59 uses
'

usage() {
	sed -n '2,14p' "$0" | sed 's/^# \{0,1\}//'
}

die() {
	echo "bootstrap: $*" >&2
	exit 1
}

from=
verify=
force=
while [ $# -gt 0 ]; do
	case $1 in
	--from)
		[ $# -ge 2 ] || die "--from needs a vcc"
		from=$2
		shift 2
		;;
	--from=*)
		from=${1#--from=}
		shift
		;;
	--verify) verify=1; shift ;;
	--force) force=1; shift ;;
	-h | --help) usage; exit 0 ;;
	*) usage >&2; die "unknown argument: $1" ;;
	esac
done

# What it needs, all checked before anything runs.
missing=
for tool in git cargo diff; do
	command -v "$tool" >/dev/null 2>&1 || missing="$missing $tool"
done
[ -z "$missing" ] || die "missing:$missing (install them and rerun)"

root=$(cd "$(dirname "$0")" && git rev-parse --show-toplevel) ||
	die "not in a git repository"
cd "$root"

if [ -n "$from" ]; then
	case $from in
	/*) ;;
	*) from=$(cd "$(dirname "$from")" && pwd)/$(basename "$from") ;;
	esac
	[ -f "$from" ] && [ -x "$from" ] || die "--from: $from is not an executable"
fi

if [ -z "$force" ] && [ -n "$(git status --porcelain -- src rs)" ]; then
	git status --short -- src rs >&2
	die "uncommitted changes in src/ or rs/ (commit them, or rerun with --force)"
fi

head=$(git rev-parse HEAD)
short() { git rev-parse --short "$1"; }

cache=${XDG_CACHE_HOME:-$HOME/.cache}/vandorf/bootstrap

# The rows this commit needs: those whose commit is a strict ancestor of
# HEAD, as "compiler-sha commit-sha" lines. With --from, none.
rows=
prev=cargo
if [ -z "$from" ]; then
	# shellcheck disable=SC2046
	set -- $(printf '%s\n' "$CHAIN" | sed 's/#.*//')
	while [ $# -gt 0 ]; do
		[ $# -ge 2 ] || die "the chain has an incomplete row: $1"
		compiler=$1 commit=$2
		shift 2
		if [ "$compiler" != cargo ]; then
			given=$compiler
			compiler=$(git rev-parse --verify -q "$compiler^{commit}") ||
				die "commit $given isn't in this clone (a shallow clone? run: git fetch --unshallow)"
		fi
		sha=$(git rev-parse --verify -q "$commit^{commit}") ||
			die "commit $commit isn't in this clone (a shallow clone? run: git fetch --unshallow)"
		[ "$compiler" = "$prev" ] ||
			die "the chain is broken: $commit is built by $compiler, but the row before builds $prev"
		prev=$sha
		[ "$sha" != "$head" ] || break
		git merge-base --is-ancestor "$sha" "$head" || break
		rows="$rows$compiler $sha
"
	done
	[ -n "$rows" ] || die "HEAD ($(short "$head")) is older than the chain: check out a later commit"
fi

# A Go toolchain, only if a commit it builds has a [go] backend.
needs_go=
for sha in $(printf '%s' "$rows" | awk '{ print $2 }') "$head"; do
	if git show "$sha:vandorf.toml" 2>/dev/null | grep -q '^\[go\]'; then
		needs_go=$(short "$sha")
	fi
done
if [ -n "$needs_go" ] && ! command -v go >/dev/null 2>&1; then
	die "missing: go (commit $needs_go builds Go)"
fi

# Temporary worktrees, removed on exit, failures included.
tmpdir=${TMPDIR:-/tmp}
tmp=$(mktemp -d "${tmpdir%/}/vandorf-bootstrap.XXXXXX")
cleanup() {
	status=$?
	trap - EXIT INT TERM
	for wt in "$tmp"/wt-*; do
		[ -d "$wt" ] && git -C "$root" worktree remove --force "$wt" >/dev/null 2>&1
	done
	rm -rf "$tmp"
	git -C "$root" worktree prune
	exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

nrows=$(printf '%s' "$rows" | grep -c . || true)
total=$((nrows + 2))
[ -z "$verify" ] || total=$((total + 1))
step=0

name() { # the compiler of a row, as the progress lines show it
	if [ "$1" = cargo ]; then echo cargo; elif [ "$1" = "$first" ]; then echo "reference@$(short "$1")"; else echo "vcc@$(short "$1")"; fi
}

# fail <step> <command>: says which step failed and how to rerun it by hand.
fail() {
	echo >&2
	echo "bootstrap: step [$step/$total] failed: $1" >&2
	echo "to rerun it by hand:" >&2
	echo "  $2" >&2
	exit 1
}

# The latest row whose vcc is cached: the rows up to it are skipped.
first=$(printf '%s' "$rows" | awk 'NR == 1 { print $2 }')
skip=0
i=0
for sha in $(printf '%s' "$rows" | awk '{ print $2 }'); do
	i=$((i + 1))
	[ ! -x "$cache/$sha/vcc" ] || skip=$i
done

compiler_bin=$from
i=0
for sha in $(printf '%s' "$rows" | awk '{ print $2 }'); do
	i=$((i + 1))
	step=$((step + 1))
	compiler=$(printf '%s' "$rows" | awk -v n="$i" 'NR == n { print $1 }')
	label="$(name "$compiler") builds $(short "$sha")"
	out=$cache/$sha/vcc
	if [ "$i" -le "$skip" ]; then
		if [ "$i" -eq "$skip" ]; then
			echo "[$step/$total] $label (cached: $out)"
		else
			echo "[$step/$total] $label (skipped: a later compiler is cached)"
		fi
		compiler_bin=$out
		continue
	fi
	echo "[$step/$total] $label"
	wt=$tmp/wt-$(short "$sha")
	git worktree add --detach "$wt" "$sha" >/dev/null 2>&1 ||
		fail "$label: git worktree add" "git worktree add --detach $wt $sha"
	if [ "$compiler" = cargo ]; then
		cmd="cargo build --release --manifest-path $wt/Cargo.toml"
		$cmd </dev/null || fail "$label" "git worktree add --detach $wt $sha && $cmd"
		built=$wt/target/release/vandorf
	else
		cmd="cd $wt && $compiler_bin build"
		(cd "$wt" && "$compiler_bin" build </dev/null) ||
			fail "$label" "git worktree add --detach $wt $sha && $cmd"
		built=$wt/rs/target/debug/vcc
	fi
	[ -x "$built" ] || fail "$label: it didn't produce $built" "git worktree add --detach $wt $sha && $cmd"
	mkdir -p "$cache/$sha"
	cp "$built" "$out.tmp" && mv "$out.tmp" "$out"
	git worktree remove --force "$wt" >/dev/null 2>&1 || true
	compiler_bin=$out
done

# The final build, the only one in the working tree: the last compiler
# builds HEAD, then HEAD's vcc rebuilds itself, so the generated code is its
# own.
vcc=$root/rs/target/debug/vcc
if [ -n "$from" ]; then from_name=$from; else from_name=$(name "$(printf '%s' "$rows" | awk 'END { print $2 }')"); fi
step=$((step + 1))
label="$from_name builds $(short "$head") (the working tree)"
echo "[$step/$total] $label"
"$compiler_bin" build </dev/null || fail "$label" "cd $root && $compiler_bin build"
[ -x "$vcc" ] || fail "$label: it didn't produce $vcc" "cd $root && $compiler_bin build"

step=$((step + 1))
label="vcc@$(short "$head") rebuilds itself"
echo "[$step/$total] $label"
"$vcc" build </dev/null || fail "$label" "cd $root && rs/target/debug/vcc build"

if [ -n "$verify" ]; then
	step=$((step + 1))
	label="the fixed point: vcc@$(short "$head") rebuilds itself identically"
	echo "[$step/$total] $label"
	cp -R rs/src/vcc "$tmp/vcc-gen"
	cp -R rs/src/bin "$tmp/bin-gen"
	"$vcc" build </dev/null || fail "$label" "cd $root && rs/target/debug/vcc build"
	if ! diff -r "$tmp/vcc-gen" rs/src/vcc || ! diff -r "$tmp/bin-gen" rs/src/bin; then
		fail "$label: the generated code changed" \
			"cp -R rs/src/vcc /tmp/vcc-gen && rs/target/debug/vcc build && diff -r /tmp/vcc-gen rs/src/vcc"
	fi
	echo "fixed point holds"
fi

echo "vcc for $(short "$head"): $vcc"

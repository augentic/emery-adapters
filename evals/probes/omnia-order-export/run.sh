#!/bin/sh
# Probes one commit of an Omnia order-export target from outside Emery.
#
#   run.sh <repository> <commit> <first|amended> <out-dir>
#
# Resolves <commit> to one SHA, exports exactly that SHA from <repository>
# to <out-dir>/export, builds its root component there with the commit's own
# lock, stages the probe crate under <out-dir>/probe over this repository's
# Cargo.lock, and runs it. <out-dir> must not exist yet, so no run mixes
# files with an earlier one. Both builds go under this repository's target/,
# never into <out-dir>: the component's in a directory of this run's own,
# the probe's in one every run shares.
#
# The component build runs the commit's own build scripts and proc macros
# as you. The cleared environment keeps credentials held in variables out of
# it, but it is no sandbox: files under your home stay readable. Probe only
# commits whose inputs are the pilot's reviewed synthetic fixture.
set -eu

[ $# -eq 4 ] || { echo "usage: $0 <repository> <commit> <first|amended> <out-dir>" >&2; exit 64; }
repository=$1
commit=$2
phase=$3
out=$4
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)

[ ! -e "$out" ] || { echo "$out already exists; name a fresh output directory" >&2; exit 64; }
sha=$(git -C "$repository" rev-parse --verify "$commit^{commit}")
mkdir -p "$out/export" "$out/probe/tests"
out=$(cd "$out" && pwd)
builds="$root/target/eval/probes/omnia-order-export"
export_target="$builds/exports/$(printf '%s' "$out" | shasum -a 256 | cut -c 1-16)"

# the exact commit, pinned once
printf '%s\n' "$sha" > "$out/commit"
git -C "$repository" archive "$sha" | tar -x -C "$out/export"

# its root component, from its own lock, in a build directory no earlier export left
rm -rf "$export_target"
(
    cd "$out/export"
    env -i PATH="$PATH" HOME="$HOME" TMPDIR="${TMPDIR:-/tmp}" LANG="${LANG:-C}" \
        cargo build --locked --release --target wasm32-wasip3 --target-dir "$export_target"
) > "$out/build.log" 2>&1 || { echo "component build failed: $out/build.log" >&2; exit 2; }
guest=$(find "$export_target/wasm32-wasip3/release" -maxdepth 1 -name '*.wasm' -print)
[ "$(printf '%s\n' "$guest" | wc -l)" -eq 1 ] || { echo "expected one root component, found: $guest" >&2; exit 2; }
shasum -a 256 "$guest" > "$out/component.sha256"

# the probe, over this repository's lock
cp "$here/manifest.toml" "$out/probe/Cargo.toml"
cp "$here/tests/probe.rs" "$out/probe/tests/probe.rs"
cp "$root/Cargo.lock" "$out/probe/Cargo.lock"
shasum -a 256 "$root/Cargo.lock" "$here/manifest.toml" "$here/tests/probe.rs" > "$out/probe.sha256"

status=0
PROBE_GUEST="$guest" PROBE_PHASE="$phase" \
    cargo test --offline --manifest-path "$out/probe/Cargo.toml" \
    --target-dir "$builds/probe" -- --nocapture \
    > "$out/probe.log" 2>&1 || status=$?
grep '^probe ' "$out/probe.log" || true

# every package the probe built is one this repository's lock pins
pinned() { awk '/^name = /{n=$3} /^version = /{print n, $3}' "$1" | sort -u; }
pinned "$root/Cargo.lock" > "$out/lock.root"
pinned "$out/probe/Cargo.lock" | grep -v '^"omnia-order-export-probe" ' | comm -23 - "$out/lock.root" > "$out/lock.drift"
if [ -s "$out/lock.drift" ]; then
    echo "the probe built packages the lock does not pin: $out/lock.drift" >&2
    exit 3
fi
exit $status

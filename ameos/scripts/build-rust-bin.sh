# SPDX-License-Identifier: BSD-2-Clause
# Shared implementation for the AmeOS Rust binary build entry points.

name=${0##*/}
name=${name%.sh}
fail() { printf '%s: %s\n' "$name" "$*" >&2; exit 1; }

plan=no
offline=
destdir=/
destdir_given=no
while [ "$#" -gt 0 ]; do
    case "$1" in
    --plan|--dry-run) plan=yes; shift ;;
    --offline) offline=--offline; shift ;;
    --destdir)
        [ "$#" -ge 2 ] || fail "missing value for $1"
        destdir=$2
        destdir_given=yes
        shift 2
        ;;
    --help) sed -n '3,/^set -eu/{ /^set -eu/d; s/^# \{0,1\}//; p; }' "$0"; exit 0 ;;
    *) fail "unknown argument: $1" ;;
    esac
done

case "$destdir" in /*) ;; *) fail '--destdir must be an absolute path' ;; esac
if [ "$plan" = no ] || [ "$destdir_given" = yes ]; then
    [ -d "$destdir" ] || fail "destdir does not exist: $destdir"
fi
while [ "$destdir" != / ] && [ "${destdir%/}" != "$destdir" ]; do
    destdir=${destdir%/}
done
workspace=$(CDPATH= cd -- "$scriptdir/.." && pwd -P)
manifest="$workspace/Cargo.toml"
[ -f "$manifest" ] || fail "workspace manifest not found: $manifest"
dest="${destdir%/}$bin_dir/$crate"
built="$workspace/target/release/$crate"

printf '%s: cargo build --release --locked%s --manifest-path ameos/Cargo.toml -p %s\n' "$name" "${offline:+ $offline}" "$crate"
printf '%s: install -m 0755 ameos/target/release/%s -> %s\n' "$name" "$crate" "$dest"
if [ "$plan" = yes ]; then
    printf '%s: plan only, nothing was built or installed\n' "$name"
    exit 0
fi

[ "$(uname -s)" = FreeBSD ] || fail "building $crate requires native FreeBSD"
command -v cargo >/dev/null 2>&1 || fail 'cargo is required'
unset CARGO_TARGET_DIR CARGO_BUILD_TARGET
if [ -n "$offline" ]; then
    cargo build --release --locked --offline --manifest-path "$manifest" -p "$crate" ||
        fail 'offline cargo build failed; ensure required crates are cached in CARGO_HOME'
else
    cargo build --release --locked --manifest-path "$manifest" -p "$crate"
fi
[ -f "$built" ] || fail "build did not produce $built"

mkdir -p "$(dirname -- "$dest")"
tmp=$(mktemp "$dest.tmp.XXXXXX")
trap 'rm -f "$tmp"' EXIT
trap 'exit 1' HUP INT TERM
install -m 755 "$built" "$tmp"
mv "$tmp" "$dest"
trap - EXIT HUP INT TERM
printf '%s: installed %s\n' "$name" "$dest"

#!/bin/sh
# SPDX-License-Identifier: BSD-2-Clause
# Install the AmeOS desktop package manifest on a prepared FreeBSD system or
# staged target root (online or from an offline staged package repository).
#
# Default mode is a read-only plan. Package mutation requires the explicit
# --apply flag and a native FreeBSD host.
#
# Usage:
#   sh ameos/scripts/install-desktop-packages.sh [--dry-run|--apply]
#       [--manifest PATH] [--repo-dir DIR] [--rootdir DIR] [--abi ABI]
#
# Options:
#   --dry-run        Print the install plan without modifying anything (default).
#   --apply          Install packages (native FreeBSD only).
#   --manifest PATH  Package manifest file (default: desktop-amd64.pkglist).
#   --repo-dir DIR   Offline staged package repository root (zero network).
#   --rootdir DIR    Target root directory (default: /; e.g. /mnt in bsdinstall).
#   --abi ABI        Override pkg ABI (e.g. FreeBSD:16:amd64).
#   --help           Show this message.
set -eu

fail() {
    printf 'install-desktop-packages: %s\n' "$*" >&2
    exit 1
}

usage() {
    sed -n '3,/^set -eu/{ /^set -eu/d; s/^# \{0,1\}//; p; }' "$0"
}

scriptdir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
root=$(CDPATH= cd -- "$scriptdir/../.." && pwd -P)
. "$scriptdir/desktop-packages-lib.sh"

manifest=
repo_dir=
rootdir=/
abi=
apply=no

while [ "$#" -gt 0 ]; do
    case "$1" in
    --apply) apply=yes; shift ;;
    --dry-run|--plan) apply=no; shift ;;
    --manifest)
        [ "$#" -ge 2 ] || fail "missing value for $1"
        manifest=$2
        shift 2
        ;;
    --repo-dir)
        [ "$#" -ge 2 ] || fail "missing value for $1"
        repo_dir=$2
        shift 2
        ;;
    --rootdir)
        [ "$#" -ge 2 ] || fail "missing value for $1"
        rootdir=$2
        shift 2
        ;;
    --abi)
        [ "$#" -ge 2 ] || fail "missing value for $1"
        abi=$2
        shift 2
        ;;
    --help) usage; exit 0 ;;
    *) fail "unknown argument: $1" ;;
    esac
done

if [ -z "$manifest" ]; then
    if [ -f "$root/ameos/packages/desktop-amd64.pkglist" ]; then
        manifest="$root/ameos/packages/desktop-amd64.pkglist"
    elif [ -f "$scriptdir/desktop-amd64.pkglist" ]; then
        manifest="$scriptdir/desktop-amd64.pkglist"
    else
        fail 'manifest not found (pass --manifest PATH)'
    fi
fi
[ -f "$manifest" ] || fail "manifest not found: $manifest"

case "$rootdir" in
/*) ;;
*) fail '--rootdir must be an absolute path' ;;
esac
while [ "$rootdir" != / ] && [ "${rootdir%/}" != "$rootdir" ]; do
    rootdir=${rootdir%/}
done
root_prefix="${rootdir%/}"

if [ -n "$repo_dir" ]; then
    case "$repo_dir" in
    /*) ;;
    *) fail '--repo-dir must be an absolute path' ;;
    esac
    case "$repo_dir" in
    *[!a-zA-Z0-9_./-]*|*/../*|*/./*|*/..|*/.|*//*)
        fail '--repo-dir must use simple path components'
        ;;
    esac
    while [ "$repo_dir" != / ] && [ "${repo_dir%/}" != "$repo_dir" ]; do
        repo_dir=${repo_dir%/}
    done
    [ -d "$repo_dir" ] || fail "repo directory not found: $repo_dir"
fi

if [ -n "$abi" ]; then
    case "$abi" in .|..|*[!A-Za-z0-9:._-]*) fail "invalid --abi value: $abi" ;; esac
fi

read_desktop_package_manifest "$manifest"

printf 'Manifest: %s\n' "$manifest"
if [ -n "$repo_dir" ]; then
    printf 'Mode: offline (%s)\n' "$repo_dir"
else
    printf '%s\n' 'Mode: online (configured pkg repository)'
fi
if [ "$rootdir" != / ]; then
    printf 'Target root: %s\n' "$rootdir"
fi
printf '%s\n' 'Packages:'
printf '%s\n' "$packages" | sed 's/^/  /'

if [ "$apply" = no ]; then
    printf '%s\n' 'Plan only: no packages changed. Use --apply to install after reviewing.'
    # pkg dry-run still contacts the configured repository, so it is explicit
    # rather than part of the default offline plan.
    exit 0
fi

[ "$(uname -s)" = FreeBSD ] || fail 'desktop package installation requires native FreeBSD'
[ -d "$rootdir" ] || fail "target root directory does not exist: $rootdir"

# Keep the package list as separate argv entries; do not pass it through eval.
# Package names were validated above against [A-Za-z0-9+_.-] without leading '-'.
set -f
# shellcheck disable=SC2086
set -- $packages
set +f
chroot_cmd="${AMEOS_CHROOT:-chroot}"

if [ -z "$repo_dir" ]; then
    # pkg itself resolves dependencies and verifies repository signatures.
    set -- install --yes -- "$@"
    if [ -n "$abi" ]; then
        set -- -o "ABI=$abi" "$@"
    fi
    if [ "$rootdir" = / ]; then
        command -v pkg >/dev/null 2>&1 || fail 'pkg is required'
        pkg "$@"
    else
        "$chroot_cmd" "$rootdir" env ASSUME_ALWAYS_YES=yes /usr/sbin/pkg "$@"
    fi
    printf '%s\n' 'Desktop packages installed.'
    exit 0
fi

# ── Offline installation from a staged repository (--repo-dir) ────────────────
# Detect ABI strictly offline first so a fresh host with only the /usr/sbin/pkg
# bootstrap shim never triggers an implicit online bootstrap.
if [ -z "$abi" ] && [ -f "$repo_dir/PACKAGES-MANIFEST.txt" ]; then
    abi=$(sed -n 's/^pkg_abi=//p' "$repo_dir/PACKAGES-MANIFEST.txt" | head -n 1)
fi
if [ -z "$abi" ] && [ -f "$repo_dir/../profile.env" ]; then
    abi=$(sed -n 's/^PKG_ABI=//p' "$repo_dir/../profile.env" | head -n 1)
fi
if [ -z "$abi" ]; then
    profile=desktop-amd64
    profile_conf="$root/ameos/profiles/$profile.conf"
    if [ -f "$profile_conf" ]; then
        load_desktop_package_profile "$profile_conf"
        abi=$pkg_abi
    fi
fi
if [ -z "$abi" ]; then
    # Fall back to a unique staged ABI directory containing Latest/pkg.pkg.
    abi_matches=0
    abi_candidate=
    for entry in "$repo_dir"/*; do
        if [ -d "$entry" ] && [ -f "$entry/Latest/pkg.pkg" ]; then
            abi_candidate=$(basename "$entry")
            abi_matches=$((abi_matches + 1))
        fi
    done
    if [ "$abi_matches" -eq 1 ]; then
        abi="$abi_candidate"
    fi
fi
if [ -z "$abi" ] && command -v pkg >/dev/null 2>&1 && pkg -N >/dev/null 2>&1; then
    abi=$(pkg config ABI 2>/dev/null || true)
fi
[ -n "$abi" ] || fail 'could not determine PKG_ABI for offline repo (pass --abi ABI)'
case "$abi" in .|..|*[!A-Za-z0-9:._-]*) fail "invalid ABI: $abi" ;; esac

abi_repo="$repo_dir/$abi"
pkg_archive="$abi_repo/Latest/pkg.pkg"
[ -d "$abi_repo" ]    || fail "offline repo ABI directory not found: $abi_repo"
[ -f "$pkg_archive" ] || fail "offline pkg bootstrap archive not found: $pkg_archive"
verify_offline_manifest "$repo_dir" "$abi"

if [ "$rootdir" = / ]; then
    tmp_dir=$(mktemp -d "${TMPDIR:-/tmp}/ameos-offline-repo.XXXXXX")
    visible_dir=$tmp_dir
else
    mkdir -p "$root_prefix/tmp"
    tmp_dir=$(mktemp -d "$root_prefix/tmp/ameos-offline-repo.XXXXXX")
    visible_dir="/tmp/$(basename "$tmp_dir")"
fi
mounted_repo=
cleanup() {
    if [ -n "$mounted_repo" ]; then
        umount "$mounted_repo" || fail "cannot unmount temporary offline repo at $mounted_repo"
    fi
    rm -rf "$tmp_dir"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
mkdir "$tmp_dir/repos"

if [ "$rootdir" = / ]; then
    pkg_bin="${AMEOS_PKG_STATIC:-}"
    if [ -z "$pkg_bin" ]; then
        if [ -x /usr/local/sbin/pkg-static ]; then
            pkg_bin=/usr/local/sbin/pkg-static
        else
            base_pkg="${AMEOS_BASE_PKG:-/usr/sbin/pkg}"
            if [ ! -x "$base_pkg" ]; then
                base_pkg=$(command -v pkg 2>/dev/null || true)
            fi
            [ -n "$base_pkg" ] || fail 'pkg is required to bootstrap offline repository'
            cp "$pkg_archive" "$tmp_dir/pkg.pkg"
            verify_offline_bootstrap "$tmp_dir/pkg.pkg"
            env ASSUME_ALWAYS_YES=yes SIGNATURE_TYPE=none "$base_pkg" add "$tmp_dir/pkg.pkg"
            if [ -x /usr/local/sbin/pkg-static ]; then
                pkg_bin=/usr/local/sbin/pkg-static
            else
                pkg_bin=$(command -v pkg 2>/dev/null || true)
            fi
        fi
    fi
    [ -n "$pkg_bin" ] && [ -x "$pkg_bin" ] || fail 'pkg-static not available after offline bootstrap'
    write_offline_repo_config "$abi_repo" "$offline_pubkey" > "$tmp_dir/repos/AmeOS-offline.conf"
else
    # Map the read-only media into the same namespace as pkg and its settings.
    mkdir "$tmp_dir/media"
    mount -t nullfs -o ro "$abi_repo" "$tmp_dir/media"
    mounted_repo="$tmp_dir/media"
    cp "$offline_pubkey" "$tmp_dir/pkg-repo.pub"
    write_offline_repo_config "$visible_dir/media" "$visible_dir/pkg-repo.pub" > "$tmp_dir/repos/AmeOS-offline.conf"

    pkg_bin=/usr/local/sbin/pkg-static
    if [ ! -x "$root_prefix$pkg_bin" ]; then
        cp "$pkg_archive" "$tmp_dir/pkg.pkg"
        verify_offline_bootstrap "$tmp_dir/pkg.pkg"
        "$chroot_cmd" "$rootdir" env ASSUME_ALWAYS_YES=yes SIGNATURE_TYPE=none /usr/sbin/pkg add "$visible_dir/pkg.pkg"
    fi
    [ -x "$root_prefix$pkg_bin" ] || fail "target pkg-static not found after bootstrap: $root_prefix$pkg_bin"
fi

run_offline_pkg() {
    set -- env ASSUME_ALWAYS_YES=yes REPO_AUTOUPDATE=no \
        "$pkg_bin" -o "ABI=$abi" -o "REPOS_DIR=$visible_dir/repos" "$@"
    if [ "$rootdir" != / ]; then
        set -- "$chroot_cmd" "$rootdir" "$@"
    fi
    "$@"
}
run_offline_pkg update -f
run_offline_pkg install --yes --no-repo-update -- "$@"
cleanup
trap - EXIT HUP INT TERM
printf '%s\n' 'Desktop packages installed.'

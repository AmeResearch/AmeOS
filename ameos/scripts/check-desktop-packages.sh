#!/bin/sh
# SPDX-License-Identifier: BSD-2-Clause
# Validate an AmeOS pkg manifest without contacting a repository.
set -eu

fail() {
    printf 'check-desktop-packages: %s\n' "$*" >&2
    exit 1
}

scriptdir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
root=$(CDPATH= cd -- "$scriptdir/../.." && pwd -P)
. "$scriptdir/desktop-packages-lib.sh"
profile=desktop-amd64
manifest=

while [ "$#" -gt 0 ]; do
    case "$1" in
    --profile)
        [ "$#" -ge 2 ] || fail "missing value for $1"
        profile=$2
        shift 2
        ;;
    --manifest)
        [ "$#" -ge 2 ] || fail "missing value for $1"
        manifest=$2
        shift 2
        ;;
    --help|-h)
        printf 'Usage: sh ameos/scripts/check-desktop-packages.sh [--profile NAME] [--manifest PATH]\n'
        exit 0
        ;;
    *) fail "unknown argument: $1" ;;
    esac
done

case "$profile" in
*[!a-zA-Z0-9._-]*|*..*) fail "invalid --profile name: $profile" ;;
esac
[ -n "$manifest" ] || manifest="$root/ameos/packages/$profile.pkglist"
load_desktop_package_profile "$root/ameos/profiles/$profile.conf"
read_desktop_package_manifest "$manifest"
printf 'check-desktop-packages: %s contains %s packages for %s\n' \
    "$manifest" "$count" "$PKG_ABI"

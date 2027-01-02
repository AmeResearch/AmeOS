#!/bin/sh
# SPDX-License-Identifier: BSD-2-Clause
# Build the AmeDE binary from source on FreeBSD and install it over the overlay.
#
# Usage:
#   sh ameos/scripts/build-desktop.sh [--plan|--dry-run] [--offline] [--destdir DIR]
#
# Options:
#   --plan, --dry-run  Print the build and install steps without changing anything.
#   --offline          Pass --offline to cargo (fail if crates are not cached).
#   --destdir DIR      Absolute root to install into (default: /); must already exist.
#   --help             Show this message.
set -eu

scriptdir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
crate=amede
bin_dir=/usr/local/bin
. "$scriptdir/build-rust-bin.sh"

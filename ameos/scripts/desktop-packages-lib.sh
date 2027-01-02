# SPDX-License-Identifier: BSD-2-Clause
# Shared manifest and offline repository helpers. Callers define fail().

load_desktop_package_profile() {
    [ -f "$1" ] || fail "profile not found: $1"
    . "$1"
    validate_desktop_package_profile
}

validate_desktop_package_profile() {
    [ "${WITH_PACKAGES:-no}" = yes ] || fail "$profile is not a package-enabled profile (WITH_PACKAGES!=yes)"
    pkg_abi=${PKG_ABI:-}
    pkg_repo_branch=${PKG_REPO_BRANCH:-}
    case "$pkg_abi" in
    ''|.|..|*[!A-Za-z0-9:._-]*) fail "missing or invalid PKG_ABI: $pkg_abi" ;;
    esac
    case "$pkg_repo_branch" in
    ''|.|..|*[!A-Za-z0-9:._-]*) fail "missing or invalid PKG_REPO_BRANCH: $pkg_repo_branch" ;;
    esac
}

read_desktop_package_manifest() {
    [ -f "$1" ] || fail "package manifest not found: $1"
    packages=
    count=0
    while IFS= read -r line || [ -n "$line" ]; do
        case "$line" in
        ''|[[:space:]]*|'#'*) continue ;;
        -*|*[!A-Za-z0-9+_.-]*) fail "invalid package name in $1: $line" ;;
        esac
        packages="${packages:+$packages
}$line"
        count=$((count + 1))
    done < "$1"
    [ "$count" -gt 0 ] || fail "manifest has no packages: $1"
}

archive_sha256() (
    output=$(openssl dgst -sha256 -r < "$1") || exit 1
    printf '%s\n' "${output%% *}"
)

archive_inventory() (
    cd "$1/All" || exit 1
    archives=$(find . -type f -name '*.pkg') || exit 1
    [ -n "$archives" ] || exit 1
    sorted=$(printf '%s\n' "$archives" | LC_ALL=C sort) || exit 1
    while IFS= read -r archive; do
        digest=$(archive_sha256 "$archive") || exit 1
        printf '  %s  %s\n' "$digest" "${archive#./}"
    done <<EOF
$sorted
EOF
)

verify_offline_manifest() {
    offline_manifest="$1/PACKAGES-MANIFEST.txt"
    offline_pubkey="$1/pkg-repo.pub"
    [ -s "$offline_manifest" ] && [ -s "$offline_pubkey" ] && [ -s "$offline_manifest.sig" ] ||
        fail 'offline repo is missing its signed package inventory or public key; stage it again'
    openssl dgst -sha256 -verify "$offline_pubkey" -signature "$offline_manifest.sig" "$offline_manifest" >/dev/null ||
        fail 'invalid offline package inventory signature'
    [ "$(sed -n 's/^pkg_abi=//p' "$offline_manifest")" = "$2" ] || fail 'signed package inventory has the wrong ABI'
    bootstrap_sha256=$(sed -n 's/^pkg_bootstrap_sha256=//p' "$offline_manifest")
    [ -n "$bootstrap_sha256" ] || fail 'signed package inventory is missing the bootstrap checksum'
}

verify_offline_bootstrap() {
    actual_sha256=$(archive_sha256 "$1") || fail "cannot hash offline pkg bootstrap archive: $1"
    [ "$actual_sha256" = "$bootstrap_sha256" ] || fail 'offline pkg bootstrap checksum mismatch'
}

write_offline_repo_config() {
    cat <<EOF
AmeOS_offline: {
  url: "file://${1}",
  mirror_type: "none",
  signature_type: "pubkey",
  pubkey: "${2}",
  enabled: yes
}
EOF
}

# AmeOS Layer Audit

**Date:** 2027-01-02
**Scope:** `ameos/` only (KLD modules, compatibility layer, loader, graphics, desktop, scripts, CI)
**Build status at audit time:** all Rust workspaces green (79 loader+gfx tests, 73 AmeDE `--no-default-features`, 28 kmod)

Findings are grouped by severity. Each entry includes the file and line(s), the observed code, and a concrete fix.
The findings below describe the pre-fix tree. See [Resolution](#resolution) for the changes.

---

## HIGH

### H1 — `ameos/scripts/build-release.sh:471-493` — Unsigned stock-FreeBSD artifacts shipped as AmeOS release media

`release_make release` builds four images: `disc1.iso`, `bootonly.iso`, `memstick.img`, and `mini-memstick.img`. Only `disc1.iso` receives the AmeOS overlay (lines 435-466). The other three are plain FreeBSD builds. After `release_make install` all four are renamed to `AmeOS-<ver>-amd64-*`, checksummed, and optionally signify-signed as a unit — so every release emits `AmeOS-<ver>-amd64-bootonly.iso` and `AmeOS-<ver>-amd64-mini-memstick.img` that install unmodified FreeBSD. The post-build assertions at lines 472-473 check only disc1/memstick, so nothing catches this.

```sh
# build-release.sh ~488
sha256 "$release"-* > CHECKSUM.SHA256   # includes bootonly and mini-memstick
```

**Fix:** delete the unwanted images immediately after `release_make install`, before the checksum step:

```sh
rm -f "$workdir/artifacts/$release-bootonly.iso" \
      "$workdir/artifacts/$release-mini-memstick.img"
```

---

### H2 — `ameos/desktop/src/lock.rs:27,811-823` — Custom SHA-256 KDF; 4096 iterations

The screen lock derives its passcode hash with a hand-rolled iterated-SHA-256 construction, not PBKDF2 or Argon2:

```rust
const HASH_ITERATIONS: u32 = 4096;   // lock.rs:27

fn derive_key(passcode: &[u8], salt: &[u8; 16]) -> [u8; 32] {
    let mut initial = Vec::with_capacity(salt.len() + passcode.len());
    initial.extend_from_slice(salt);
    initial.extend_from_slice(passcode);
    let mut state = sha256(&initial);           // salt || passcode → SHA-256
    for round in 0..HASH_ITERATIONS {
        let mut buf = [0u8; 32 + 16 + 4];
        buf[..32].copy_from_slice(&state);
        buf[32..48].copy_from_slice(salt);
        buf[48..52].copy_from_slice(&round.to_be_bytes());
        state = sha256(&buf);                   // no HMAC
    }
    state
}
```

Two problems. The construction uses no HMAC, so it is not PBKDF2 and has received no external cryptographic review. The iteration count is 4096, roughly 150× below OWASP's 2023 floor of 600,000 for PBKDF2-SHA256; a stolen hash file cracks in seconds on consumer GPU hardware.

**Fix:** replace `derive_key` with a vetted crate. For a `no_std`-compatible, dependency-light option use `pbkdf2` (crates.io) with `HmacSha256` and at least 600,000 iterations, or `argon2` with Argon2id. Update `HASH_ITERATIONS` and the stored hash format (add a version prefix so future migration is possible).

---

## MEDIUM

### M1 — `ameos/scripts/bsdinstall-post-configure.sh:98-102` — `ntpd_enable` dropped unconditionally

The rc.conf merge loop special-cases `ntpd_enable`, `ntpd_flags`, and `zfs_enable` with an unconditional `continue`, bypassing the key-presence check that other keys receive. On a default desktop install where the user never touched NTP settings, the `ntpd_enable="YES"` from `overlay/etc/rc.conf.local` is silently discarded — contradicting `overlay/README.md:27`.

**Fix:** remove the `ntpd_enable|ntpd_flags` arm from the special-case match and route those keys through the same guard as every other `*=*` key. Keep only the `hostname` arm (which has its own re-add logic at lines 113-115).

---

### M2 — `ameos/scripts/apply-overlay.sh` — Missing `umask 022`

The script has no `umask` call. Files not explicitly `chmod`-ed by the case at lines 194-198 — `etc/xdg/foot/foot.ini`, `etc/xdg/wayfire/wayfire-amede.ini`, `etc/os-release`, `etc/pkg/AmeOS.conf` — are created via `sed > "$tmp"` with the caller's umask. Release builds call the script with `umask 022` (set in `build-release.sh:288`), so release media is fine. The documented standalone usage, run as root with `umask 077`, produces `0600` session configs that make the desktop session fail and `os-release` unreadable to non-root tooling.

**Fix:** add `umask 022` near the top of `apply-overlay.sh`, after `set -eu`.

---

### M3 — `ameos/scripts/stage-desktop-packages.sh:245` + `install-desktop-packages.sh:227-234` — Offline pkg repo unsigned

The staged offline repo is generated without a signing key:

```sh
env ASSUME_ALWAYS_YES=yes INSTALL_AS_USER=yes pkg repo "$repo_dir"
```

Both the verify path and the installer consume it with `signature_type: "none"`. Any `.pkg` archive replaced inside the staged repo after `pkg repo` runs will install on the target without any pkg-level check. The online repo path (in `overlay/etc/pkg/AmeOS.conf`) correctly uses `signature_type: "fingerprints"`, which makes the offline gap visible.

**Fix:** sign the staged repo at build time (`pkg repo "$repo_dir" <key>` — `build-pkgs.sh:308-314` already models this), ship the corresponding public key in the media payload, and switch the offline repo conf to `signature_type: "fingerprints"` with a `fingerprints:` directory installed to the target.

---

### M4 — `ameos/scripts/stage-desktop-packages.sh:112-130` — `--verify` checks name presence, not archive integrity

The pre-embed gate confirms each manifested package has _some_ archive file on disk:

```sh
found=$(find "$repo_dir/All" -type f -name "${name}-[0-9]*.pkg" | head -n 1)
[ -n "$found" ] || fail "offline repository $repo_dir is missing package archive for: $name"
```

`--dry-run` confirms dependency resolution but does not checksum archives. A corrupted or replaced archive passes this check and gets baked into signed release media.

**Fix:** at staging time, extend `PACKAGES-MANIFEST.txt` (already enumerates archives at lines 260-273) with a `sha256` per archive; in `--verify`, recompute and compare digests, not just names.

---

### M5 — `ameos/scripts/validate-amede-vps.sh:46-81` — No cleanup trap; crashed amede reports OK

A headless weston is backgrounded with no `trap`, so any `set -e` exit before the explicit `kill` leaks the process. After `sleep 5` the script reports `"Wayland test: OK (amede launched and ran for 5s)"` without checking whether amede is still alive — an amede that crashed at t=0 passes because `kill` on a dead PID succeeds silently.

**Fix:**

```sh
trap 'kill "$WESTON_PID" "$AMEDE_PID" 2>/dev/null || true' EXIT
```

Add `kill -0 "$AMEDE_PID" 2>/dev/null || fail "amede exited early"` after the sleep, before printing OK.

---

### M6 — `ameos/scripts/bsdinstall-post-configure.sh:171,193-196` — Silent package-install skip when `PKG_ABI` is malformed

When `STAGED_PACKAGES=yes` in `profile.env` but `PKG_ABI` is missing or unparseable, the abi directory check fails and the code falls through to `log "no offline package repo staged on media; skipping package install."` — which is false and hides a media defect.

**Fix:** when `staged=yes` but the directory check fails, call `report_failure "media advertises staged packages but repo is missing or ABI unresolvable ($media_dir/packages/$pkg_abi)"` instead of entering the skip branch.

---

## LOW

### L1 — `ameos/scripts/sign-release.sh:149` — Unsigned `CHECKSUM.SHA512` silently passes `--verify`

`--sign` only signs SHA512 when `CHECKSUM.SHA512` is non-empty (line 127). `--verify` checks it only when `CHECKSUM.SHA512.sig` already exists (line 149). A release directory containing an unsigned `CHECKSUM.SHA512` verifies cleanly. SHA256 covers all artifacts, so no artifact goes unverified, but the SHA512 manifest could be tampered undetected.

**Fix:** in `--verify`, when `[ -s CHECKSUM.SHA512 ]` is true but `CHECKSUM.SHA512.sig` is absent, emit a warning or fail rather than skipping.

---

### L2 — `ameos/scripts/build-release.sh:486-490` — `ftp/MANIFEST` not included in the signed manifest

`sha256 "$release"-*` covers only files matching the `$release-*` glob; the `ftp/MANIFEST` (which holds `sha256` digests for `base.txz`, `kernel.txz`, etc.) is outside that pattern and ships unsigned.

**Fix:** fold `ftp/MANIFEST` into the `CHECKSUM.SHA256` set, or document that its integrity is implied by the signed disc1.iso contents.

---

### L3 — `ameos/overlay/boot/loader.conf.local:6` — `loader_brand="AmeOS"` has no effect

`stand/lua/drawer.lua`'s `getBranddef()` only recognizes `"fbsd"` and `"none"`; a `"AmeOS"` argument returns nil and the default brand renders instead. The custom `loader_menu_title` on line 7 works correctly.

**Fix:** set `loader_brand="none"` to get the titleless display the `loader_menu_title` implies, or add an `"ameos"` entry to `branddefs` in the tree if brand art is wanted.

---

### L4 — `ameos/overlay/README.md:20-44` — Two files missing from the table

`etc/sysctl.conf.local` and `usr/local/bin/ame-term-idle` are installed by `apply-overlay.sh` but do not appear in the README's file table.

---

### L5 — `ameos/scripts/build-release.sh:203` — Console profile plan output is misleading

The plan prints `"Overlay: … applied via apply-overlay.sh"` for all profiles. For console builds, `stage_overlay` only produces `$release-overlay.tar`; the overlay is not applied to the media. Readers following the plan would expect a configured console ISO.

**Fix:** make the plan line conditional: for console, print `"Overlay: rendered to $release-overlay.tar (apply manually after install)"`.

---

### L6 — `ameos/ports/build-pkgs.sh:294-295` — No check for bootstrapped pkg

On a fresh host where only the bootstrap shim `/usr/sbin/pkg` exists, `pkg create` produces a shim error with no useful diagnosis.

**Fix:** add `"$pkg_bin" -N >/dev/null 2>&1 || fail 'pkg is not bootstrapped; run: pkg bootstrap'` after the `command -v` check.

---

### L7 — `ameos/ports/build-pkgs.sh:297-306` — Prior-version archives accumulate across `--build` runs

Nothing removes previous-version archives before `pkg repo` indexes the output directory. Repeated `--build` runs with different `--version` values leave a confusing mixed repo.

**Fix:** before the build loop, remove `"$outdir/packages/$pkg-"*.pkg` for each selected package.

---

### L8 — `ameos/scripts/install-desktop-packages.sh:169,279-282` — `--rootdir` host-path mixing untested natively

Both the online chroot-less and offline `pkg-static --rootdir` paths rely on `-o REPOS_DIR=<host path>` not being resolved under the rootdir. The tests mock pkg, so no native CI validates this assumption. The comment at lines 263-267 documents the dependency.

**Fix:** add a native CI check, or use the always-safe `chroot "$rootdir" pkg install` pattern used for the bootstrap at line 274.

---

### L9 — `ameos/scripts/apply-overlay.sh:144` — Overly broad README.md exclusion

```sh
find "$overlay" -type f ! -name 'README.md' > "$raw_list"
```

This excludes any `README.md` at any depth, not just the overlay root. A future `usr/local/share/doc/…/README.md` would be silently dropped from images.

**Fix:** `find "$overlay" -type f ! -path "$overlay/README.md"`.

---

### L10 — `ameos/loader/src/main.rs:673` — 60-second reboot wait is undocumented

```rust
println!("Waiting for system reboot/poweroff...");
std::thread::sleep(Duration::from_secs(60));
```

The intent is correct (wait for the kernel to die after signaling PID 1), but the value is unexplained and cannot be overridden by automated test harnesses.

**Fix:** add a one-line comment explaining the purpose (`// PID 1 may take up to ~30s to teardown; 60s is a safe upper bound`) and consider reading an environment override for testing: `AMEOS_REBOOT_WAIT_SECS`.

---

### L11 — `ameos/scripts/build-release.sh:362` — Unquoted variable expansion

```sh
sh "$src/ameos/scripts/build-loader.sh" $rust_offline_flag \
```

`$rust_offline_flag` is the only unquoted variable expansion in the file. The value is script-controlled (empty or `--offline`), so it is not a security issue, but it fails `shellcheck` and is inconsistent with the rest of the file.

**Fix:** `${rust_offline_flag:+"$rust_offline_flag"}`.

---

### L12 — Repeated code across four scripts

The manifest parse/validate loop exists verbatim in `build-release.sh:139-147`, `stage-desktop-packages.sh:95-109`, `install-desktop-packages.sh:112-126`, and `check-desktop-packages.sh:52-60` (the `build-release.sh` copy lacks the entry-count check the others share). Profile sourcing and `PKG_ABI`/`PKG_REPO_BRANCH` validation also appears in four scripts. `build-loader.sh` and `build-desktop.sh` are ~95% identical.

**Fix:** factor a small `ameos/scripts/lib.sh` and a shared `build-rust-bin.sh`.

---

## NIT

### N1 — KLD Makefiles: `bsd.kmod.mk` placement inconsistent

`ame-led/Makefile` and `ame-coretemp/Makefile` place `.include <bsd.kmod.mk>` at line 10, before their custom `ame_X_rs.o:` rules. The reference convention (ame-null, ame-backlight) puts the include last, after all variable definitions and custom rules.

**Fix:** move `.include <bsd.kmod.mk>` to the final line in both Makefiles, matching ame-null and ame-backlight.

---

### N2 — `ameos/loader/src/backend.rs:519` — Specific CPU model in stub output

The `#[cfg(not(target_os = "freebsd"))]` development stub prints `"hw.model: Intel(R) Core(TM) i7-9700K CPU @ 3.60GHz"` as "sample output". This is fine as a stub but could mislead a developer checking the output on non-x86 hardware.

**Fix:** use a generic placeholder: `"hw.model: Example CPU @ 0.00GHz"`.

---

### N3 — `ameos/overlay/etc/rc.conf.local:9-10` — Misleading comment

```sh
# Keep /var/run/os-release from being overwritten with stock FreeBSD metadata
osrelease_enable="NO"
```

`osrelease_enable="NO"` prevents the file from being _created_, not from being overwritten. Reword: `"Do not generate stock /var/run/os-release; AmeOS ships /etc/os-release directly"`.

---

### N4 — `ameos/overlay/boot/loader.conf.local:14` — Dead `vfs.root.mountfrom.options`

`vfs.root.mountfrom.options="rw"` is the default on UFS-root systems, and on ZFS-root boots the ZFS boot path ignores it. The line has no effect.

---

### N5 — `ameos/scripts/build-loader.sh:9` — `--dry-run` missing from usage header

Line 33 accepts `--plan|--dry-run` but the usage header at line 9 documents only `--plan`. `build-desktop.sh` documents both correctly.

---

### N6 — `ameos/ports/build-pkgs.sh:261` — `grep -Evc` exits 1 on all-blank plist

`grep -Evc '^[[:space:]]*($|#)' "$ports_dir/$pkg/pkg-plist"` exits 1 with zero matches on an all-blank/all-comment plist, aborting with no diagnostic message.

**Fix:** `entries=$(grep -Evc '^[[:space:]]*($|#)' "..." || true)` and emit `fail "empty pkg-plist for $pkg"` when `entries` is 0.

---

### N7 — `ameos/scripts/bsdinstall-post-configure.sh:124,171` — `PKG_ABI` used before charset validation

`read_meta PKG_ABI` feeds a directory path before the `*[!A-Za-z0-9:._-]*` guard that `install-desktop-packages.sh` and other scripts apply. Build-controlled input, but inconsistent.

---

### N8 — `ameos/scripts/build-release.sh:337` — Dead `PKG_TIMESTAMP` variable

`PKG_TIMESTAMP` is set in the environment for reproducible builds, but `NOPKGBASE=yes` on line 338 disables the pkgbase flow that consumes it. Harmless leftover.

---

### N9 — `ameos/scripts/build-release.sh:491-493` — No automatic post-sign verification

After calling `sign-release.sh --sign`, there is no `sign-release.sh --verify` round-trip. A wrong key or mis-signing would only be discovered downstream.

**Fix:** add `sh "$src/ameos/scripts/sign-release.sh" --verify --pubkey "$sign_pubkey" --artifacts-dir "$workdir/artifacts"` immediately after the sign step.

---

### N10 — `ameos/overlay/README.md:29-42` — Only `amede-session` drift is checked

`check-amede-session.sh:22` compares `desktop/session/amede-session` against the overlay copy but does not loop over the other ten `scripts/`↔`overlay/` pairs that the README says are "kept identical".

**Fix:** add a loop to `check-amede-session.sh` `cmp`-ing every tool pair, or promote it to a CI step.

---

## Summary

| Severity | Count |
|----------|-------|
| High     | 2     |
| Medium   | 6     |
| Low      | 12    |
| Nit      | 10    |
| **Total**| **30**|

All findings are based on direct code reads of the `ameos/` tree. The two High findings are the only ones requiring immediate action before the next release:

- **H1** ships plain-FreeBSD installer images under the AmeOS name in every build.
- **H2** means any stolen lock-hash file is trivially crackable with consumer GPU hardware.

The Medium findings (M1–M6) are correctness or integrity gaps that affect real install or build scenarios but not the running system's security boundary. The Low and Nit findings are hardening and consistency improvements.

## Resolution

| Findings | Change |
|---|---|
| H1, L1–L2, N9 | Publish only full release media, include `ftp/MANIFEST` in the release checksums, and verify both signed manifests after signing. |
| H2 | New lock credentials use Argon2id and OS-generated salts. Existing `v1` credentials still work; reset the passcode to rewrite its hash. |
| M1, M6, N7 | Preserve explicit installer settings, apply NTP defaults where unset, and reject malformed or missing staged repository data. |
| M2, L3–L4, L9, N3–N4, N10 | Fix overlay permissions, README handling, loader defaults, and documentation; validate duplicate scripts and themes. |
| M3–M4, L8 | Sign the offline catalog and package inventory, verify archive checksums and the bootstrap package, and run target installs in the target chroot. Older unsigned staging directories must be regenerated. |
| M5 | Validate the windowed binary, fail if it exits early, and clean up the headless compositor and test session. |
| L5–L7, L11–L12, N5–N6, N8 | Correct build plans and diagnostics, retire old package versions, and share package and Rust build logic. |
| L10, N1–N2 | Clarify the reboot wait and development stub, and standardize the KLD Makefiles' include order. |

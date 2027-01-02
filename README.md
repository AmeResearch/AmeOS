**English** | [Русский](README.ru.md) | [日本語](README.ja.md)

AmeOS
=====

AmeOS is an experimental FreeBSD-based desktop operating system built around
the custom AmeDE desktop environment: top bar, dock, quick terminal, and the
Amaterasu, Sakura, and OLED themes.

<p align="center">
  <img src="ameos/previews/sakura.png" alt="AmeDE in the Sakura theme" width="100%">
</p>

<details>
<summary>Screenshots</summary>

<p align="center">
  <img src="ameos/previews/amaterasu.png" alt="AmeDE in the Amaterasu theme" width="49%">
  <img src="ameos/previews/oled.png" alt="AmeDE in the OLED theme" width="49%">
</p>
<p align="center">
  <img src="ameos/previews/control.png" alt="AmeDE control center" width="49%">
  <img src="ameos/previews/launcher.png" alt="AmeDE application launcher" width="49%">
</p>

</details>

**Stage: functional semi-console prototype.** A full build of the compact
profile has been completed; userland, the GENERIC kernel, and ISO/USB media
were built and checksum-verified. Media boot, offline BIOS/UFS installation,
and booting the installed system have been verified; known limitations are
documented in the validation report. Independently from the console image, the
[windowed AmeDE prototype](ameos/desktop/README.md) is available on top of the
software [graphics API](ameos/graphics/README.md).
See the [base image validation report](ameos/docs/validation-2026-11.md).

- [Project website](https://ameos.umi-kujou.ru/)
- [AmeOS components](ameos/README.md)
- [Build instructions](ameos/docs/build.md)
- [Architecture](ameos/docs/architecture.md)
- [Roadmap and readiness criteria](ameos/docs/roadmap.md)

The current base is FreeBSD 16.0-CURRENT. The pinned upstream revision is
recorded in [ameos/base-revision](ameos/base-revision); this file does not
update the source tree automatically. The first profile, `base-amd64`, uses
the GENERIC kernel and standard FreeBSD ISO/USB release tooling with no
external packages. A full build requires a dedicated FreeBSD/amd64 VM;
Windows/Git Bash can be used to inspect the build plan and run the tooling
tests.

Preview the release plan from the repository root in a POSIX shell without
creating any files:

```sh
sh ameos/scripts/build-release.sh --plan --workdir /var/tmp/ameos-base-001
```

For this command, the parent directory must already exist while the working
directory itself must not exist yet. AmeOS changes live separately from the
inherited FreeBSD tree. Upstream licenses and copyright notices are preserved;
see [COPYRIGHT](COPYRIGHT).

FreeBSD Source (upstream reference):
---------------
This is the top level of the FreeBSD source directory.

FreeBSD is an operating system used to power modern servers, desktops, and embedded platforms.
A large community has continually developed it for more than thirty years.
Its advanced networking, security, and storage features have made FreeBSD the platform of choice for many of the busiest web sites and most pervasive embedded networking and storage devices.

For copyright information, please see [the file COPYRIGHT](COPYRIGHT) in this directory.
Additional copyright information also exists for some sources in this tree - please see the specific source directories for more information.

The Makefile in this directory supports a number of targets for building components (or all) of the FreeBSD source tree.
See build(7), config(8), [FreeBSD handbook on building userland](https://docs.freebsd.org/en/books/handbook/cutting-edge/#makeworld), and [Handbook for kernels](https://docs.freebsd.org/en/books/handbook/kernelconfig/) for more information, including setting make(1) variables.

For information on the CPU architectures and platforms supported by FreeBSD, see the [FreeBSD
website's Platforms page](https://www.freebsd.org/platforms/).

For official FreeBSD bootable images, see the [release page](https://download.freebsd.org/ftp/releases/ISO-IMAGES/).

Source Roadmap:
---------------
| Directory | Description |
| --------- | ----------- |
| bin | System/user commands. |
| cddl | Source code for third-party software under the Common Development and Distribution License. |
| contrib | Source code for third-party software. |
| crypto | Source code for cryptographic libraries and commands (see [crypto/README](crypto/README)). |
| etc | Template files for /etc. |
| include | System include files. |
| kerberos5 | Build system for Kerberos 5 (Heimdal). |
| krb5 | Build system for Kerberos 5 (MIT). |
| lib | System libraries. |
| libexec | System commands intended to be executed by other commands or daemons. |
| packages | Base system packages. |
| release | Makefiles and scripts used for building releases and VM images. |
| rescue | Build system for statically linked /rescue commands. |
| sbin | System commands. |
| secure | Source code for cryptographic libraries and commands (excluding Kerberos). |
| share | Shared resources. |
| stand | Boot loader sources. |
| sys | Kernel sources (see [sys/README.md](sys/README.md)). |
| targets | Support for experimental `DIRDEPS_BUILD` |
| tests | Tests which can be run by Kyua.  See [tests/README](tests/README) for additional information. |
| tools | Ancillary utilities and tests (not included in the build). |
| usr.bin | User commands. |
| usr.sbin | System administration commands. |

For information on synchronizing your source tree with one or more of the FreeBSD Project's development branches, please see [FreeBSD Handbook](https://docs.freebsd.org/en/books/handbook/cutting-edge/#current-stable).

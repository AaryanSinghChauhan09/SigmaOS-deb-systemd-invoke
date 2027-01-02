# SigmaOS-deb-systemd-invoke

deb-systemd-invoke-compatible systemctl wrapper respecting policy-rc.d

**Status:** Implemented · stability `beta` · rust · GPL-3.0-or-later

## Component Contract

- **Provides:** `deb-systemd-invoke`, `sigmaos-deb-systemd-invoke`
- **Depends on:** none declared
- **Test evidence:** `cargo test; 94/94 differential scenarios vs real deb-systemd-invoke; tests/build-deb.sh PASS`
- **Next milestone:** deb-systemd-helper companion integration

## Overview

`deb-systemd-invoke`-compatible wrapper around `systemctl` for maintainer
scripts, respecting `policy-rc.d` under `DPKG_ROOT`. Implements the full
action surface: `start`/`restart` (with is-enabled/is-active filtering and
per-user-instance dispatch), `stop`, `daemon-reload`/`daemon-reexec` (dbus
and `--no-dbus` signal paths), and pass-through `exec` for everything else.

## Usage

```
deb-systemd-invoke [--user|--system] [--no-dbus] ACTION [UNIT...]
```

Environment: `DPKG_ROOT` (prefixes the policy-rc.d path), `PATH`
(systemctl/dpkg/kill resolution).

## Fidelity notes

Byte-identical observable behaviour vs the reference Perl tool,
including: Getopt::Long case-insensitive prefix matching and permuting;
unknown options dropped from `@ARGV`; `policy-rc.d` invoked via
`sh -c` with the unit interpolated unquoted; perl `$?`/`$!`
wait-status semantics (signal death reads as exit 0); the
`@start_units` cross-instance accumulation quirk; uninitialized-`$action`
warnings at the reference script's exact line numbers; and `exec`
pass-through with `Can't exec` rc-0 failure.

## Verification

Differential-tested against the reference implementation: 94/94
scenario sequences identical (stdout, stderr, exit codes, and the full
systemctl/policy-rc.d/kill call log).

## Packaging

`scripts/build-deb.sh` builds the binary with cargo and packs it as
`sigmaos-deb-systemd-invoke_<ver>_<arch>.deb` via `dpkg-deb` for the SigmaOS Debian overlay
(`SigmaOS-pkgs-deb`, suite `trixie-sigmaos`). The binary
installs as `/usr/bin/sigmaos-deb-systemd-invoke` — never the upstream archive name — so
it cannot collide with the corresponding Debian package.
`tests/build-deb.sh` verifies the package. Flags: `--debug`,
`--output=DIR`, `--version=VER` (default `0.1.0-1` from `Cargo.toml`).

## What's next

- Declared next milestone: deb-systemd-helper companion integration
- Harden edge cases, extend differential tests against the reference behavior, and wire the component into the ISO image / dependent suites.
- Agent entry points: `AGENTS.md` (rules), `STATUS.md` (current state + fleet connections), `COMPONENT.toml` (contract), `wiki/` (full docs).

## See Also

## Links

- [Repository](https://github.com/AaryanSinghChauhan09/SigmaOS-deb-systemd-invoke)
- [README](../README.md) · [AGENTS](../AGENTS.md) · [COMPONENT.toml](../COMPONENT.toml)
- [SigmaOS Fleet Registry](https://github.com/AaryanSinghChauhan09/SigmaOS)
- [SigmaOS Documentation](https://github.com/AaryanSinghChauhan09/SigmaOS/wiki)

# SigmaOS-deb-systemd-invoke Component Wiki

deb-systemd-invoke-compatible systemctl wrapper respecting policy-rc.d

## Overview

SigmaOS-deb-systemd-invoke is a SigmaOS component. **Language:** rust · **Tier:** 2 · **Stability:** beta

**Provides:** `deb-systemd-invoke`, `sigmaos-deb-systemd-invoke`

**Depends on:** (none)

**License:** GPL-3.0-or-later · **Maturity:** Implemented

**Test evidence:** cargo test; 94/94 differential scenarios vs real deb-systemd-invoke; tests/build-deb.sh PASS

## Engineering principles

SigmaOS components follow fleet-wide rules: single responsibility,
fail-fast errors, secure defaults, SOLID/GRASP, DRY/KISS/YAGNI,
AAA + FIRST testing, SigmaOS identity only, GPL-3.0-or-later, and
`#![forbid(unsafe_code)]` outside kernel/driver modules.

## Development & verification

Run the build/test/lint gates before committing:

```sh
cargo build
cargo test
cargo clippy -- -D warnings
cargo fmt --check
```

See `AGENTS.md` and `COMPONENT.toml` for the full contract and agent rules.

## Roadmap

**Next milestone:** deb-systemd-helper companion integration

## See Also

- [Home](Home.md)
- [SigmaOS connector](https://github.com/AaryanSinghChauhan09/SigmaOS) — fleet registry and hub

---

*This page summarizes registry metadata; implementation details are established from the component repository's source, CI, and release evidence.*

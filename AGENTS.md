# AGENTS.md — SigmaOS-deb-systemd-invoke

## Build & Test

```sh
cargo build
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

## Rules

- No unsafe code (`#![forbid(unsafe_code)]`).
- No hardcoded secrets — env vars or secret manager only.
- GPL-3.0-or-later. SigmaOS identity only.
- Single `main` branch; tests follow AAA pattern.
- Component manifest: `COMPONENT.toml`. Interconnect: `tools-sigmaos.sh`.
- NO DEMO & NO STUB — real working code only.
- Fidelity target: byte-identical observable behaviour vs the reference
  `deb-systemd-invoke` (call argv, diagnostics, exit codes, perl
  wait-status and Getopt::Long quirks).

## Repository Skill

- Read `.agents/skills/sigmaos-deb-systemd-invoke-maintenance/SKILL.md` before changing code, tests, manifests, or documentation.

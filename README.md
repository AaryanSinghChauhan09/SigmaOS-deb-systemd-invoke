# SigmaOS-deb-systemd-invoke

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

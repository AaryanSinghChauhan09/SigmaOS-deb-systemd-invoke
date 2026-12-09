//! deb-systemd-invoke — wrapper around systemctl, respecting policy-rc.d.
//!
//! Faithful port of the reference Perl implementation: Getopt::Long-style
//! option parsing (case-insensitive unambiguous prefixes, permuting),
//! policy-rc.d gating under DPKG_ROOT, the start/restart enabled+active
//! filtering, per-user-instance dispatch, the --no-dbus signal paths, and
//! perl `system()`/backtick/`die`/`exec` semantics including `$!`/`$?`
//! exit-status quirks.

#![forbid(unsafe_code)]

use std::io;
use std::os::unix::process::CommandExt;
use std::process::{Command, ExitStatus, Stdio};

/// Perl wait-status approximation. `$?` is the raw wait status:
/// exited(N) is N<<8, signal death is the signal number, failed spawn -1.
#[derive(Clone, Copy)]
enum QMark {
    Ran(ExitStatus),
    /// system() spawn failure: `$!` holds the errno, `$?` is -1.
    SpawnFailed,
}

impl QMark {
    /// `$? >> 8` — the exit code perl compares against.
    fn exit8(self) -> i64 {
        match self {
            QMark::Ran(st) => match st.code() {
                Some(c) => c as i64,
                None => 0, // signaled: low byte only, >>8 yields 0
            },
            QMark::SpawnFailed => -1,
        }
    }
    /// `system(...) == 0` — true only for a clean exit(0).
    fn is_zero(self) -> bool {
        matches!(self, QMark::Ran(st) if st.success())
    }
}

pub struct Ctx {
    /// `$0` — program name as invoked.
    prog: String,
    /// `$ENV{DPKG_ROOT}` ("" when unset/empty).
    dpkg_root: String,
    /// `$!` — errno of the last failed spawn; persists across successes.
    errno: i32,
}

fn errno_str(errno: i32) -> String {
    if errno == 0 {
        return String::new();
    }
    let s = io::Error::from_raw_os_error(errno).to_string();
    match s.rfind(" (os error") {
        Some(i) => s[..i].to_string(),
        None => s,
    }
}

fn record_spawn_err(ctx: &mut Ctx, e: &io::Error) {
    ctx.errno = e.raw_os_error().unwrap_or(0);
}

/// perl `system(LIST)` — argv form, no shell, inherited stdio.
fn system_argv(ctx: &mut Ctx, argv: &[String]) -> QMark {
    match Command::new(&argv[0]).args(&argv[1..]).status() {
        Ok(st) => QMark::Ran(st),
        Err(e) => {
            record_spawn_err(ctx, &e);
            QMark::SpawnFailed
        }
    }
}

/// perl `system(SCALAR)` — one string through /bin/sh -c, inherited stdio.
fn system_sh(ctx: &mut Ctx, script: &str) -> QMark {
    match Command::new("sh").arg("-c").arg(script).status() {
        Ok(st) => QMark::Ran(st),
        Err(e) => {
            record_spawn_err(ctx, &e);
            QMark::SpawnFailed
        }
    }
}

/// perl backticks — capture stdout, stderr inherited.
/// Returns (stdout, $?).
fn backtick(ctx: &mut Ctx, script: &str) -> (String, QMark) {
    let child = Command::new("sh")
        .arg("-c")
        .arg(script)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn();
    match child {
        Ok(c) => match c.wait_with_output() {
            Ok(out) => (
                String::from_utf8_lossy(&out.stdout).into_owned(),
                QMark::Ran(out.status),
            ),
            Err(e) => {
                record_spawn_err(ctx, &e);
                (String::new(), QMark::SpawnFailed)
            }
        },
        Err(e) => {
            record_spawn_err(ctx, &e);
            (String::new(), QMark::SpawnFailed)
        }
    }
}

/// perl `chomp` — remove one trailing input record separator ("\n").
fn perl_chomp(s: &mut String) {
    if s.ends_with('\n') {
        s.pop();
    }
}

/// perl `-x` — effective-executable check.
fn is_executable(path: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    match std::fs::metadata(path) {
        Ok(m) => m.is_file() && m.permissions().mode() & 0o111 != 0,
        Err(_) => false,
    }
}

// ---------------- Getopt::Long emulation ----------------
//
// Default Getopt::Long config observed on the reference tool:
// case-insensitive, unambiguous-prefix (auto_abbrev) matching, no bundling,
// options permuted out of @ARGV, `--` ends option processing, lone `-` is
// positional, unknown options print `Unknown option: NAME` and are dropped,
// `=value` on a flag prints `Option CANON does not take an argument`.

#[derive(Clone, Copy, PartialEq)]
enum Opt {
    User,
    System,
    NoDbus,
}

const OPTS: [(&str, Opt); 3] = [
    ("user", Opt::User),
    ("system", Opt::System),
    ("no-dbus", Opt::NoDbus),
];

fn canon(opt: Opt) -> &'static str {
    match opt {
        Opt::User => "user",
        Opt::System => "system",
        Opt::NoDbus => "no-dbus",
    }
}

/// Resolve an option name case-insensitively: exact match first, then
/// unique-prefix (auto_abbrev). Returns None for unknown/ambiguous.
fn resolve_opt(name: &str) -> Option<Opt> {
    if name.is_empty() {
        return None;
    }
    let lower = name.to_lowercase();
    for (spec, opt) in OPTS {
        if spec == lower {
            return Some(opt);
        }
    }
    let mut found = None;
    for (spec, opt) in OPTS {
        if spec.starts_with(&lower) {
            if found.is_some() {
                return None;
            }
            found = Some(opt);
        }
    }
    found
}

/// Parse the part after the dashes. `=value` in first position means the
/// whole remainder is the (unknown) name, matching `--=x` → `=x`.
/// Returns (resolved_opt, has_value, name-as-shown-in-errors).
fn parse_opt_arg(rest: &str) -> (Option<Opt>, bool, &str) {
    if rest.starts_with('=') {
        return (None, false, rest);
    }
    match rest.find('=') {
        Some(i) => (resolve_opt(&rest[..i]), true, &rest[..i]),
        None => (resolve_opt(rest), false, rest),
    }
}

fn getopt<F: FnMut(&str)>(args: &[String], mut err: F) -> (bool, bool, Vec<String>) {
    let mut is_system = true;
    let mut use_dbus = true;
    let mut positional = Vec::new();
    let mut options_done = false;
    for arg in args {
        if !options_done {
            if arg == "--" {
                options_done = true;
                continue;
            }
            let rest = if let Some(r) = arg.strip_prefix("--") {
                Some(r)
            } else if arg.len() > 1 && arg.starts_with('-') {
                arg.strip_prefix('-')
            } else {
                None
            };
            if let Some(rest) = rest {
                if !rest.is_empty() {
                    let (opt, has_value, shown) = parse_opt_arg(rest);
                    match opt {
                        Some(o) => {
                            if has_value {
                                err(&format!("Option {} does not take an argument\n", canon(o)));
                            } else {
                                match o {
                                    Opt::User => is_system = false,
                                    Opt::System => is_system = true,
                                    Opt::NoDbus => use_dbus = false,
                                }
                            }
                        }
                        None => {
                            err(&format!("Unknown option: {}\n", shown));
                        }
                    }
                    continue;
                }
                // Unreachable for "--" (handled above); lone "-" is positional.
            }
        }
        positional.push(arg.clone());
    }
    (is_system, use_dbus, positional)
}

impl Ctx {
    pub fn new(prog: &str) -> Self {
        Ctx {
            prog: prog.to_string(),
            dpkg_root: std::env::var("DPKG_ROOT").unwrap_or_default(),
            errno: 0,
        }
    }

    pub fn with_dpkg_root(prog: &str, dpkg_root: &str) -> Self {
        Ctx {
            prog: prog.to_string(),
            dpkg_root: dpkg_root.to_string(),
            errno: 0,
        }
    }

    /// perl `die "msg"` — appends ` at PROG line N.` when msg lacks \n.
    /// Exit = `$!` if nonzero, else `$?>>8` if nonzero, else 255.
    fn die_at(&self, msg: &str, line: u32, qmark: QMark) -> i32 {
        if msg.ends_with('\n') {
            eprint!("{}", msg);
        } else {
            eprintln!("{} at {} line {}.", msg, self.prog, line);
        }
        if self.errno != 0 {
            self.errno
        } else {
            let rc = qmark.exit8();
            if rc != 0 {
                rc as i32
            } else {
                255
            }
        }
    }

    pub fn run(&mut self, args: &[String]) -> i32 {
        // `if (@ARGV < 2)` runs before GetOptions, on raw argv.
        if args.len() < 2 {
            eprintln!(
                "Syntax: {} <action> [<unit file> [<unit file> ...]]",
                self.prog
            );
            return 1;
        }

        let (is_system, use_dbus, positionals) = getopt(args, |s| eprint!("{}", s));

        let policyhelper = if !self.dpkg_root.is_empty() {
            format!("{}{}", self.dpkg_root, "/usr/sbin/policy-rc.d")
        } else {
            "/usr/sbin/policy-rc.d".to_string()
        };

        // my @units = @ARGV; my $action = shift @units;
        let action = positionals.first().cloned().unwrap_or_default();
        let units: Vec<String> = positionals.iter().skip(1).cloned().collect();
        // join(' ', @ARGV) for the 101 message — all positionals.
        let argv_join = positionals.join(" ");

        // policy-rc.d gating.
        if is_executable(&policyhelper) {
            for unit in &units {
                // system("$ph $unit \"$action\"") — unit interpolated raw.
                let script = format!("{} {} \"{}\"", policyhelper, unit, action);
                let qm = system_sh(self, &script);
                let exitcode = qm.exit8();
                if exitcode == 101 {
                    eprintln!("{} returned 101, not running '{}'", policyhelper, argv_join);
                    return 0;
                } else if exitcode != 104 && exitcode != 0 {
                    eprintln!(
                        "deb-systemd-invoke only supports {} return codes 0, 101, and 104!",
                        policyhelper
                    );
                    eprintln!("Got return code {}, ignoring.", exitcode);
                }
            }
        }

        // User-instance setup runs for every --user invocation.
        let mut instances: Vec<String> = Vec::new();
        if !is_system {
            let (ver_out, _) = backtick(
                self,
                "systemctl --version --quiet | sed -n -r \"s/systemd ([0-9]+) \\(.*/\\1/p\"",
            );
            let mut systemctl_version = ver_out;
            perl_chomp(&mut systemctl_version);
            let cmp = system_argv(
                self,
                &[
                    "dpkg".to_string(),
                    "--compare-versions".to_string(),
                    systemctl_version.clone(),
                    "ge".to_string(),
                    "249".to_string(),
                ],
            );
            if !cmp.is_zero() {
                eprintln!(
                    "systemctl version {} does not support acting on user instance, skipping",
                    systemctl_version
                );
                return 0;
            }
            let (units_out, _) = backtick(
                self,
                "systemctl --no-legend --quiet list-units 'user@*' | sed -n -r 's/.*user@([0-9]+).service.*/\\1/p'",
            );
            // perl list context: each element keeps its trailing newline.
            instances = units_out
                .split_inclusive('\n')
                .map(str::to_string)
                .collect();
        } else {
            instances.push("system".to_string());
        }

        if action == "start" || action == "restart" {
            // @start_units accumulates across instances (upstream quirk).
            let mut start_units: Vec<String> = Vec::new();
            for instance in &instances {
                let mut instance_args: Vec<String> = Vec::new();
                if instance == "system" {
                    instance_args.push("--system".to_string());
                } else {
                    let mut id = instance.clone();
                    perl_chomp(&mut id);
                    instance_args.push("--user".to_string());
                    instance_args.push("--machine".to_string());
                    instance_args.push(format!("{}@", id));
                }
                for unit in &units {
                    // `systemctl @instance_args is-enabled -- '$unit'`
                    let script = format!(
                        "systemctl {} is-enabled -- '{}'",
                        instance_args.join(" "),
                        unit
                    );
                    let (enabled_out, _) = backtick(self, &script);
                    let unit_installed = enabled_out.contains("enabled");
                    let mut ia_argv = vec!["systemctl".to_string()];
                    ia_argv.extend(instance_args.iter().cloned());
                    ia_argv.push("--quiet".to_string());
                    ia_argv.push("is-active".to_string());
                    ia_argv.push("--".to_string());
                    ia_argv.push(unit.clone());
                    let active_qm = system_argv(self, &ia_argv);
                    let unit_active = active_qm.exit8() == 0;
                    if !unit_installed && action == "start" {
                        eprintln!("{} is a disabled or a static unit, not starting it.", unit);
                    } else if !unit_installed && !unit_active && action == "restart" {
                        eprintln!(
                            "{} is a disabled or a static unit not running, not starting it.",
                            unit
                        );
                    } else {
                        start_units.push(unit.clone());
                    }
                }
                if !start_units.is_empty() {
                    let mut argv = vec!["systemctl".to_string(), "--quiet".to_string()];
                    argv.extend(instance_args.iter().cloned());
                    argv.push(action.clone());
                    argv.extend(start_units.iter().cloned());
                    let qm = system_argv(self, &argv);
                    if !qm.is_zero() {
                        // die("Could not execute systemctl: $!") at line 148
                        let msg = format!("Could not execute systemctl: {}", errno_str(self.errno));
                        return self.die_at(&msg, 148, qm);
                    }
                }
            }
            0
        } else if action == "stop" && !is_system {
            for instance in &instances {
                let mut id = instance.clone();
                perl_chomp(&mut id);
                let mut argv = vec![
                    "systemctl".to_string(),
                    "--quiet".to_string(),
                    "--user".to_string(),
                    "--machine".to_string(),
                    format!("{}@", id),
                    action.clone(),
                ];
                argv.extend(units.iter().cloned());
                let _ = system_argv(self, &argv);
            }
            0
        } else if (action == "daemon-reload" || action == "daemon-reexec") && !is_system && use_dbus
        {
            for instance in &instances {
                let mut id = instance.clone();
                perl_chomp(&mut id);
                let _ = system_argv(
                    self,
                    &[
                        "systemctl".to_string(),
                        "--quiet".to_string(),
                        "--user".to_string(),
                        "--machine".to_string(),
                        format!("{}@", id),
                        action.clone(),
                    ],
                );
            }
            0
        } else if (action == "daemon-reload" || action == "daemon-reexec") && !use_dbus {
            let signal = if action == "daemon-reload" {
                "SIGHUP"
            } else {
                "SIGRTMIN+25"
            };
            if is_system {
                let _ = system_argv(
                    self,
                    &[
                        "kill".to_string(),
                        "-s".to_string(),
                        signal.to_string(),
                        "1".to_string(),
                    ],
                );
            } else {
                let _ = system_argv(
                    self,
                    &[
                        "systemctl".to_string(),
                        "--quiet".to_string(),
                        "kill".to_string(),
                        "--kill-whom=main".to_string(),
                        "--signal".to_string(),
                        signal.to_string(),
                        "user@*.service".to_string(),
                    ],
                );
            }
            0
        } else {
            // undef $action: every `eq` in the elsif chain above warned.
            // Order/line numbers match the reference script (115,152,160,168).
            if positionals.is_empty() {
                for line in [115u32, 115, 152, 160, 160, 168, 168] {
                    eprintln!(
                        "Use of uninitialized value $action in string eq at {} line {}.",
                        self.prog, line
                    );
                }
            }
            // exec('systemctl', @ARGV) — @ARGV = all positionals.
            let mut c = Command::new("systemctl");
            c.args(&positionals);
            let e = c.exec();
            let errno = e.raw_os_error().unwrap_or(0);
            eprintln!(
                "Can't exec \"systemctl\": {} at {} line 186.",
                errno_str(errno),
                self.prog
            );
            0
        }
    }
}

/// Entry point used by the binary.
pub fn run_default(args: &[String], prog: &str) -> i32 {
    Ctx::new(prog).run(args)
}

/// Entry point with an explicit DPKG_ROOT (tests).
pub fn run_with_root(args: &[String], prog: &str, dpkg_root: &str) -> i32 {
    Ctx::with_dpkg_root(prog, dpkg_root).run(args)
}

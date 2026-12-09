//! CLI tests for deb-systemd-invoke — spawn the real binary against a stub
//! systemctl/policy-rc.d on a private PATH and assert on exit codes, stderr,
//! and the recorded call log.

use std::path::PathBuf;
use std::process::{Command, Output};

struct Fix {
    dir: tempfile::TempDir,
    bin: PathBuf,
}

impl Fix {
    fn calls(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("calls")).unwrap_or_default()
    }
    fn write(&self, rel: &str, content: &str) {
        let p = self.dir.path().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, content).unwrap();
    }
}

fn fixture() -> Fix {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    // stub systemctl: logs argv, canned responses from $STUBDIR/canned
    std::fs::create_dir_all(root.join("stubbin")).unwrap();
    std::fs::write(
        root.join("stubbin/systemctl"),
        r#"#!/usr/bin/env bash
echo "systemctl $*" >> "$CALLS"
last=""
for a in "$@"; do last="$a"; done
case "$*" in
  *--version*) echo "systemd 255 (255.4-1ubuntu8)"; exit 0;;
  *list-units*) printf 'user@1000.service loaded active running User Manager\nuser@1001.service loaded active running User Manager\n'; exit 0;;
  *is-enabled*) f="$STUBDIR/enabled/$last"; if [ -f "$f" ]; then cat "$f"; else echo not-found; fi; exit 0;;
  *is-active*) f="$STUBDIR/active/$last"; if [ -f "$f" ]; then exit "$(cat "$f")"; else exit 3; fi;;
esac
exit "${STUB_RC:-0}"
"#,
    )
    .unwrap();
    // stub kill
    std::fs::write(
        root.join("stubbin/kill"),
        "#!/usr/bin/env bash\necho \"kill $*\" >> \"$CALLS\"\nexit \"${KILL_RC:-0}\"\n",
    )
    .unwrap();
    // policy-rc.d used both from PATH-root and DPKG_ROOT/usr/sbin
    let pol = r#"#!/usr/bin/env bash
echo "policy-rc.d $*" >> "$CALLS"
f="$STUBDIR/policy/$1"
if [ -f "$f" ]; then exit "$(cat "$f")"; fi
exit "$(cat "$STUBDIR/policy_rc" 2>/dev/null || echo 0)"
"#;
    std::fs::write(root.join("stubbin/policy-rc.d"), pol).unwrap();
    let dpkg_sbin = root.join("dpkgroot/usr/sbin");
    std::fs::create_dir_all(&dpkg_sbin).unwrap();
    std::fs::write(dpkg_sbin.join("policy-rc.d"), pol).unwrap();
    for f in ["systemctl", "kill", "policy-rc.d"] {
        let p = root.join("stubbin").join(f);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let _ = f;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(
            dpkg_sbin.join("policy-rc.d"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
    }
    Fix {
        dir,
        bin: PathBuf::from(env!("CARGO_BIN_EXE_deb-systemd-invoke")),
    }
}

fn run(fix: &Fix, args: &[&str], extra: &[(&str, &str)]) -> Output {
    let mut c = Command::new(&fix.bin);
    c.env_clear()
        .env(
            "PATH",
            format!("{}:/usr/bin:/bin", fix.dir.path().join("stubbin").display()),
        )
        .env("STUBDIR", fix.dir.path())
        .env("CALLS", fix.dir.path().join("calls"))
        .env("DPKG_ROOT", fix.dir.path().join("dpkgroot"));
    for (k, v) in extra {
        c.env(k, v);
    }
    c.args(args).output().unwrap()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

#[test]
fn aaa_syntax_requires_two_args() {
    let fix = fixture();
    // Arrange/Act/Assert: no args -> usage on stderr, rc 1
    let o = run(&fix, &[], &[]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("Syntax: "));
    assert!(stderr(&o).contains("<action>"));

    // one arg -> same
    let o = run(&fix, &["start"], &[]);
    assert_eq!(o.status.code(), Some(1));
}

#[test]
fn aaa_start_filters_to_enabled_units() {
    let fix = fixture();
    fix.write("enabled/en.enabled.service", "enabled\n");
    fix.write("enabled/dis.enabled.service", "disabled\n");
    fix.write("enabled/static.service", "static\n");
    fix.write("active/act.active.service", "0\n");
    fix.write("active/inact.inactive.service", "3\n");

    let o = run(
        &fix,
        &[
            "start",
            "en.enabled.service",
            "dis.enabled.service",
            "static.service",
            "act.active.service",
        ],
        &[],
    );

    assert_eq!(o.status.code(), Some(0));
    let err = stderr(&o);
    assert!(err.contains("dis.enabled.service is a disabled or a static unit, not starting it."));
    assert!(err.contains("static.service is a disabled or a static unit"));
    assert!(err.contains("act.active.service is a disabled or a static unit"));
    let calls = fix.calls();
    // is-enabled + is-active probed per unit, then one batched start call
    assert!(calls.contains("is-enabled -- en.enabled.service"));
    assert!(calls.contains("--quiet --system start en.enabled.service"));
    assert!(!calls.contains("start en.enabled.service dis.enabled.service"));
}

#[test]
fn aaa_restart_skips_disabled_inactive_only() {
    let fix = fixture();
    fix.write("enabled/en.enabled.service", "enabled\n");
    fix.write("enabled/dis.enabled.service", "disabled\n");
    fix.write("active/act.active.service", "0\n");
    fix.write("active/inact.inactive.service", "3\n");

    let o = run(
        &fix,
        &[
            "restart",
            "dis.enabled.service",
            "act.active.service",
            "en.enabled.service",
            "inact.inactive.service",
        ],
        &[],
    );

    assert_eq!(o.status.code(), Some(0));
    let err = stderr(&o);
    // disabled+inactive -> skipped; disabled+active and enabled+inactive -> restarted
    assert!(err.contains(
        "dis.enabled.service is a disabled or a static unit not running, not starting it."
    ));
    assert!(err.contains("inact.inactive.service is a disabled or a static unit not running"));
    assert!(!err.contains("act.active.service is a disabled"));
    let calls = fix.calls();
    assert!(calls.contains("--quiet --system restart act.active.service en.enabled.service"));
}

#[test]
fn aaa_user_mode_version_gate() {
    let fix = fixture();
    fix.write("stubbin/version_override", ""); // placeholder no-op
                                               // make systemctl report an old version: rewrite stub via env is complex;
                                               // instead use STUBDIR canned? stub prints fixed 255. Use a wrapper dir.
                                               // Simpler: point PATH at a second stubbin with old version.
    let oldbin = fix.dir.path().join("oldbin");
    std::fs::create_dir_all(&oldbin).unwrap();
    std::fs::write(
        oldbin.join("systemctl"),
        "#!/usr/bin/env bash\necho \"systemctl $*\" >> \"$CALLS\"\necho \"systemd 248 (x)\"\nexit 0\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(
            oldbin.join("systemctl"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
    }
    let o = Command::new(&fix.bin)
        .env_clear()
        .env("PATH", format!("{}:/usr/bin:/bin", oldbin.display()))
        .env("STUBDIR", fix.dir.path())
        .env("CALLS", fix.dir.path().join("calls"))
        .env("DPKG_ROOT", fix.dir.path().join("dpkgroot"))
        .args(["--user", "start", "en.enabled.service"])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(0));
    assert!(stderr(&o)
        .contains("systemctl version 248 does not support acting on user instance, skipping"));
    let calls = fix.calls();
    assert!(calls.contains("systemctl --version --quiet"));
    assert!(!calls.contains("list-units"));
}

#[test]
fn aaa_user_mode_multi_instance_duplicate_units() {
    let fix = fixture();
    fix.write("enabled/en.enabled.service", "enabled\n");
    let o = run(&fix, &["--user", "start", "en.enabled.service"], &[]);
    assert_eq!(o.status.code(), Some(0));
    let calls = fix.calls();
    // upstream quirk: @start_units accumulates across instances -> duplicated
    assert!(calls.contains("--machine 1000@ start en.enabled.service"));
    assert!(calls.contains("--machine 1001@ start en.enabled.service en.enabled.service"));
}

#[test]
fn aaa_policy_101_aborts() {
    let fix = fixture();
    fix.write("enabled/en.enabled.service", "enabled\n");
    fix.write("policy/pol101.service", "101\n");
    fix.write("policy_rc", "0\n");
    let o = run(
        &fix,
        &["start", "en.enabled.service", "pol101.service"],
        &[],
    );
    assert_eq!(o.status.code(), Some(0));
    assert!(
        stderr(&o).contains("returned 101, not running 'start en.enabled.service pol101.service'")
    );
    // only policy calls; no systemctl phase
    assert!(!fix.calls().contains("is-enabled"));
}

#[test]
fn aaa_policy_unknown_rc_warns_and_continues() {
    let fix = fixture();
    fix.write("enabled/en.enabled.service", "enabled\n");
    fix.write("policy/bad.service", "42\n");
    fix.write("policy_rc", "0\n");
    let o = run(&fix, &["start", "bad.service", "en.enabled.service"], &[]);
    assert_eq!(o.status.code(), Some(0));
    let err = stderr(&o);
    assert!(err.contains("only supports"));
    assert!(err.contains("Got return code 42, ignoring."));
    assert!(fix
        .calls()
        .contains("--quiet --system start en.enabled.service"));
}

#[test]
fn aaa_exec_branch_passes_argv() {
    let fix = fixture();
    let o = run(&fix, &["status", "foo.service"], &[]);
    // exec replaces process with systemctl; stub exits 0
    assert_eq!(o.status.code(), Some(0));
    assert!(fix.calls().contains("systemctl status foo.service"));
    // unknown options are dropped from @ARGV before exec
    let o = run(&fix, &["status", "--bogus", "foo.service"], &[]);
    assert!(stderr(&o).contains("Unknown option: bogus"));
    assert!(fix.calls().contains("systemctl status foo.service"));
    assert!(!fix.calls().contains("bogus"));
}

#[test]
fn aaa_exec_propagates_systemctl_rc() {
    let fix = fixture();
    let o = run(&fix, &["status", "foo.service"], &[("STUB_RC", "7")]);
    assert_eq!(o.status.code(), Some(7));
}

#[test]
fn aaa_no_dbus_system_uses_kill() {
    let fix = fixture();
    let o = run(&fix, &["--no-dbus", "daemon-reexec"], &[]);
    assert_eq!(o.status.code(), Some(0));
    assert!(fix.calls().contains("kill -s SIGRTMIN+25 1"));
    run(&fix, &["--no-dbus", "daemon-reload"], &[]);
    assert!(fix.calls().contains("kill -s SIGHUP 1"));
}

#[test]
fn aaa_user_stop_and_daemon_reload_per_instance() {
    let fix = fixture();
    let o = run(&fix, &["--user", "stop", "a.service", "b.service"], &[]);
    assert_eq!(o.status.code(), Some(0));
    let calls = fix.calls();
    assert!(calls.contains("--machine 1000@ stop a.service b.service"));
    assert!(calls.contains("--machine 1001@ stop a.service b.service"));

    std::fs::write(fix.dir.path().join("calls"), "").unwrap();
    let o = run(&fix, &["--user", "daemon-reload"], &[]);
    assert_eq!(o.status.code(), Some(0));
    let calls = fix.calls();
    assert!(calls.contains("--machine 1000@ daemon-reload"));
    assert!(calls.contains("--machine 1001@ daemon-reload"));
}

#[test]
fn aaa_getopt_case_and_abbrev() {
    let fix = fixture();
    // --User (case-insensitive) + --us (abbrev) -> user mode
    let o = run(&fix, &["--User", "--us", "stop", "x.service"], &[]);
    assert_eq!(o.status.code(), Some(0));
    let calls = fix.calls();
    assert!(calls.contains("--machine 1000@ stop x.service"));
    // --user=x -> does-not-take-argument, option not applied
    std::fs::write(fix.dir.path().join("calls"), "").unwrap();
    let o = run(&fix, &["--user=x", "status", "x.service"], &[]);
    assert!(stderr(&o).contains("Option user does not take an argument"));
    assert!(fix.calls().contains("systemctl status x.service"));
    assert!(!fix.calls().contains("--machine"));
}

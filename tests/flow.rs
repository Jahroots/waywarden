//! Full runs with fake compositor, rbw, menu and wtype commands. Made-up credentials.
#![cfg(target_os = "linux")]

use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf, process::Command};

/// Test directory, variable of the simulated compositor, forced menu and desktop name.
struct Env(PathBuf, &'static str, &'static str, &'static str);

impl Env {
    /// `pick`: index and exit code of the fake menu (0 Enter, 10 to 12 shortcuts, 1 cancel).
    fn new(name: &str, app: &str, password: &str, pick: &str) -> Self {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("bin")).unwrap();
        fs::write(dir.join("pick"), pick).unwrap();
        fs::write(dir.join("focus"), "7").unwrap();
        fs::write(dir.join("log"), "").unwrap();
        let secret = serde_json::json!({"data": {"username": "alice", "password": password, "totp": "x", "uris": []}});
        fs::write(dir.join("secret"), secret.to_string()).unwrap();
        let env = Self(dir, "SWAYSOCK", "", "");
        env.script("swaymsg", &format!(r#"echo "{{\"id\":$(cat $D/focus),\"pid\":1,\"focused\":true,\"app_id\":\"{app}\"}}""#));
        env.script(
            "rbw",
            r#"case $1 in
list) echo '[{"id":"id-1","name":"Demo","user":"alice","uris":[],"type":"Login"}]' ;;
get) cat $D/secret ;;
code) echo 123456 ;;
esac"#,
        );
        env.script("fuzzel", "cat >/dev/null; read -r i code <$D/pick; echo $i; exit $code");
        env.script("wtype", r#"echo "$* <$(cat)>" >>$D/log"#);
        env.script("notify-send", "true");
        env
    }

    fn script(&self, name: &str, body: &str) {
        let path = self.0.join("bin").join(name);
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// Exit status and what was sent to wtype.
    fn run(&self) -> (bool, String) {
        let path = format!("{}:/usr/bin:/bin", self.0.join("bin").display());
        let status = Command::new(env!("CARGO_BIN_EXE_waywarden"))
            .env("PATH", path)
            .env_remove("HYPRLAND_INSTANCE_SIGNATURE")
            .env_remove("NIRI_SOCKET")
            .env_remove("SWAYSOCK")
            .env("XDG_CURRENT_DESKTOP", self.3)
            .env("WAYWARDEN_MENU", self.2)
            .env(self.1, "x")
            .env("D", &self.0)
            .env("XDG_RUNTIME_DIR", &self.0)
            .env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent")
            .status()
            .unwrap();
        (status.success(), fs::read_to_string(self.0.join("log")).unwrap())
    }
}

#[test]
fn app_gets_user_tab_password_without_enter() {
    let (ok, log) = Env::new("app", "obsidian", "p@ss é", "0 0\n").run();
    assert!(ok);
    assert_eq!(log, "-k Shift_L -d 5 - <alice>\n-k Tab <>\n-k Shift_L -d 5 - <p@ss é>\n");
}

#[test]
fn totp() {
    let (ok, log) = Env::new("totp", "obsidian", "secret", "0 12\n").run();
    assert!(ok);
    assert_eq!(log, "-k Shift_L -d 5 - <123456>\n");
}

#[test]
fn single_fields() {
    for (name, pick, typed) in [("user", "0 10\n", "alice"), ("password", "0 11\n", "secret")] {
        let (ok, log) = Env::new(name, "obsidian", "secret", pick).run();
        assert!(ok);
        assert_eq!(log, format!("-k Shift_L -d 5 - <{typed}>\n"));
    }
}

#[test]
fn terminal_only_types_password() {
    for (name, pick, expected) in [
        ("term_enter", "0 0\n", (true, "-k Shift_L -d 5 - <secret>\n")),
        ("term_password", "0 11\n", (true, "-k Shift_L -d 5 - <secret>\n")),
        ("term_user", "0 10\n", (false, "")),
        ("term_totp", "0 12\n", (false, "")),
    ] {
        let (ok, log) = Env::new(name, "foot", "secret", pick).run();
        assert_eq!((ok, log.as_str()), expected, "{name}");
    }
}

#[test]
fn cancel_types_nothing() {
    // Cancelled, empty output, invalid index, index out of range.
    for (name, pick) in [("c1", "0 1\n"), ("c2", "\n"), ("c3", "-1 0\n"), ("c4", "9 0\n")] {
        assert_eq!(Env::new(name, "obsidian", "secret", pick).run(), (true, String::new()), "{name}");
    }
}

#[test]
fn focus_change_types_nothing() {
    let env = Env::new("focus", "obsidian", "secret", "0 0\n");
    env.script("fuzzel", "cat >/dev/null; echo 8 >$D/focus; echo 0");
    assert_eq!(env.run(), (false, String::new()));
}

#[test]
fn focus_change_after_user_keeps_password() {
    let env = Env::new("focus2", "obsidian", "secret", "0 0\n");
    env.script("wtype", r#"echo "$* <$(cat)>" >>$D/log; echo 8 >$D/focus"#);
    assert_eq!(env.run(), (false, "-k Shift_L -d 5 - <alice>\n".to_string()));
}

#[test]
fn newline_in_password_is_refused() {
    assert_eq!(Env::new("newline", "foot", "a\nb", "0 0\n").run(), (false, String::new()));
}

#[test]
fn hyprland_and_niri() {
    for (var, program, json) in [
        ("HYPRLAND_INSTANCE_SIGNATURE", "hyprctl", r#"{"address":"0x5f","pid":1,"class":"obsidian","title":"T"}"#),
        ("NIRI_SOCKET", "niri", r#"{"id":3,"pid":1,"app_id":"obsidian","title":"T"}"#),
    ] {
        let mut env = Env::new(program, "obsidian", "secret", "0 11\n");
        env.1 = var;
        env.script("swaymsg", "exit 1");
        env.script(program, &format!("echo '{json}'"));
        assert_eq!(env.run(), (true, "-k Shift_L -d 5 - <secret>\n".to_string()), "{program}");
    }
}

#[test]
fn unknown_compositor_is_an_error() {
    let mut env = Env::new("nocompositor", "obsidian", "secret", "0 0\n");
    env.1 = "UNRELATED";
    assert_eq!(env.run(), (false, String::new()));
}

#[test]
fn kde_and_gnome_never_fall_back_to_wtype() {
    // No session bus here, so the desktop cannot answer. tests/kde and tests/gnome cover the rest.
    for desktop in ["KDE", "ubuntu:GNOME"] {
        let mut env = Env::new(desktop.trim_start_matches("ubuntu:"), "obsidian", "secret", "0 0\n");
        env.3 = desktop;
        assert_eq!(env.run(), (false, String::new()), "{desktop}");
    }
}

#[test]
fn waits_for_the_launcher_to_close() {
    let env = Env::new("launcher", "obsidian", "secret", "0 11\n");
    // look has focus for the first two calls, then hands it back.
    env.script(
        "swaymsg",
        r#"echo x >>$D/calls
[ $(wc -l <$D/calls) -le 2 ] && id=1 app=lookapp || id=7 app=obsidian
echo "{\"id\":$id,\"pid\":1,\"focused\":true,\"app_id\":\"$app\"}""#,
    );
    assert_eq!(env.run(), (true, "-k Shift_L -d 5 - <secret>\n".to_string()));
}

#[test]
fn never_targets_a_launcher() {
    assert_eq!(Env::new("onlylauncher", "lookapp", "secret", "0 0\n").run(), (false, String::new()));
}

#[test]
fn rofi_menu() {
    for (name, pick, expected) in [
        ("rofi_enter", "0 0\n", "-k Shift_L -d 5 - <alice>\n-k Tab <>\n-k Shift_L -d 5 - <secret>\n"),
        ("rofi_password", "0 11\n", "-k Shift_L -d 5 - <secret>\n"),
        ("rofi_cancel", " 1\n", ""),
    ] {
        let mut env = Env::new(name, "obsidian", "secret", pick);
        env.2 = "rofi";
        env.script("fuzzel", "exit 99");
        env.script("rofi", "cat >/dev/null; read -r i code <$D/pick; [ -n \"$code\" ] || exit 1; echo $i; exit $code");
        assert_eq!(env.run(), (true, expected.to_string()), "{name}");
    }
}

#[test]
fn unknown_menu_is_an_error() {
    let mut env = Env::new("badmenu", "obsidian", "secret", "0 0\n");
    env.2 = "xterm";
    assert_eq!(env.run(), (false, String::new()));
}

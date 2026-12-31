//! Déroulement complet avec de faux swaymsg, rbw, fuzzel et wtype. Identifiants fictifs.

use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf, process::Command};

struct Env(PathBuf);

impl Env {
    /// `picks` : réponses successives du faux fuzzel.
    fn new(name: &str, app: &str, password: &str, picks: &str) -> Self {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("bin")).unwrap();
        fs::write(dir.join("picks"), picks).unwrap();
        fs::write(dir.join("focus"), "7").unwrap();
        fs::write(dir.join("log"), "").unwrap();
        let secret = serde_json::json!({"data": {"username": "alice", "password": password, "totp": "x", "uris": []}});
        fs::write(dir.join("secret"), secret.to_string()).unwrap();
        let env = Self(dir);
        env.script("swaymsg", &format!(r#"echo "{{\"id\":$(cat $D/focus),\"pid\":1,\"focused\":true,\"app_id\":\"{app}\"}}""#));
        env.script(
            "rbw",
            r#"case $1 in
list) echo '[{"id":"id-1","name":"Démo","user":"alice","uris":[],"type":"Login"}]' ;;
get) cat $D/secret ;;
code) echo 123456 ;;
esac"#,
        );
        env.script("fuzzel", "cat >>$D/menus; echo >>$D/menus; head -n1 $D/picks; sed -i 1d $D/picks");
        env.script("wtype", r#"echo "$* <$(cat)>" >>$D/log"#);
        env.script("notify-send", "true");
        env
    }

    fn script(&self, name: &str, body: &str) {
        let path = self.0.join("bin").join(name);
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// Code de sortie et saisies envoyées à wtype.
    fn run(&self) -> (bool, String) {
        let path = format!("{}:/usr/bin:/bin", self.0.join("bin").display());
        let status = Command::new(env!("CARGO_BIN_EXE_bw-fill"))
            .env("PATH", path)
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
    let (ok, log) = Env::new("app", "obsidian", "p@ss é", "0\n0\n").run();
    assert!(ok);
    assert_eq!(log, "-d 5 - <alice>\n-k Tab <>\n-d 5 - <p@ss é>\n");
}

#[test]
fn totp() {
    let (ok, log) = Env::new("totp", "obsidian", "secret", "0\n3\n").run();
    assert!(ok);
    assert_eq!(log, "-d 5 - <123456>\n");
}

#[test]
fn terminal_only_offers_password() {
    let env = Env::new("terminal", "foot", "secret", "0\n0\n");
    let (ok, log) = env.run();
    assert!(ok);
    assert_eq!(log, "-d 5 - <secret>\n");
    assert_eq!(fs::read_to_string(env.0.join("menus")).unwrap(), "Démo — alice\nMot de passe\n");
}

#[test]
fn cancel_types_nothing() {
    for (name, picks) in [("cancel1", ""), ("cancel2", "0\n"), ("cancel3", "-1\n")] {
        assert_eq!(Env::new(name, "obsidian", "secret", picks).run(), (true, String::new()));
    }
}

#[test]
fn focus_change_types_nothing() {
    let env = Env::new("focus", "obsidian", "secret", "0\n0\n");
    env.script("fuzzel", "cat >/dev/null; echo 8 >$D/focus; echo 0");
    assert_eq!(env.run(), (false, String::new()));
}

#[test]
fn focus_change_after_user_keeps_password() {
    let env = Env::new("focus2", "obsidian", "secret", "0\n0\n");
    env.script("wtype", r#"echo "$* <$(cat)>" >>$D/log; echo 8 >$D/focus"#);
    assert_eq!(env.run(), (false, "-d 5 - <alice>\n".to_string()));
}

#[test]
fn newline_in_password_is_refused() {
    assert_eq!(Env::new("newline", "foot", "a\nb", "0\n0\n").run(), (false, String::new()));
}

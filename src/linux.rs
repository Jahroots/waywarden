//! Linux: menu, typing, and the window to type into.

use crate::{
    Action, fill, gnome, kde, refuse_control, urls,
    window::{self, A11y, Page, Window},
};
use std::{
    io::Write,
    process::{Command, Output, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

/// In a terminal, only the password is ever typed.
const TERMINALS: &[&str] = &[
    "foot", "footclient", "kitty", "Alacritty", "com.mitchellh.ghostty", "org.wezfurlong.wezterm", "org.kde.konsole",
    "org.kde.yakuake", "org.gnome.Ptyxis", "org.gnome.Console", "org.gnome.Terminal", "gnome-terminal-server", "XTerm",
];

/// Launchers that are real windows and keep focus for a moment after starting waywarden.
/// Others (rofi, walker, fuzzel...) are layer surfaces, which most compositors do not list as windows.
const LAUNCHERS: &[&str] = &["lookapp", "org.kde.krunner", "org.kde.plasmashell", "plasmashell"];

const IN_TOOLBAR: &str = "the cursor is in the browser toolbar: click the field to fill first";

/// Only GNOME tells password fields apart, and a lone password may be meant for another kind of field.
pub const CHECKS_FIELD: bool = false;

pub fn run() -> Result<(), String> {
    // Pressing the shortcut twice must not open a second menu.
    let dir = std::env::var("XDG_RUNTIME_DIR").map_err(|_| "XDG_RUNTIME_DIR is not set")?;
    let lock = std::fs::File::create(format!("{dir}/waywarden.lock")).map_err(|e| format!("lock file: {e}"))?;
    if lock.try_lock().is_err() {
        return Ok(());
    }
    fill()
}

pub fn notify(error: &str) {
    let _ = Command::new("notify-send").args(["-a", "waywarden", "Bitwarden", error]).status();
}

/// When started from a launcher, wait for it to close.
fn wait_for_window() -> Result<Window, String> {
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        match window::focused()? {
            Some(win) if !LAUNCHERS.contains(&win.app.as_str()) => return Ok(win),
            _ if Instant::now() > deadline => return Err("no focused window".into()),
            _ => sleep(Duration::from_millis(50)),
        }
    }
}

/// Shows the logins and returns the chosen index and action, or `None` when cancelled.
pub fn menu(message: &str, items: &[String], terminal: bool) -> Result<Option<(usize, Action)>, String> {
    let lines: Vec<String> = items.iter().map(|s| s.replace(char::is_control, " ")).collect();
    let keys = if terminal {
        "Enter: password"
    } else {
        "Enter: both · Alt+i: username · Alt+m: password · Alt+c: 2FA code"
    };
    let message = format!("{message}\n{keys}");
    let input = lines.join("\n");
    let choice = std::env::var("WAYWARDEN_MENU").unwrap_or_default();
    let out = match choice.as_str() {
        "fuzzel" => fuzzel(&message, &input),
        "rofi" => rofi(&message, &input),
        // fuzzel cannot show itself on GNOME.
        "" if installed("fuzzel") && !gnome::running() => fuzzel(&message, &input),
        "" if installed("rofi") => rofi(&message, &input),
        "" if gnome::running() => Err("install rofi".into()),
        "" => Err("install fuzzel or rofi".into()),
        _ => Err("WAYWARDEN_MENU must be fuzzel or rofi".into()),
    }?;
    // fuzzel and rofi share these exit codes.
    let action = match out.status.code() {
        Some(0) => Action::Both,
        Some(10) => Action::User,
        Some(11) => Action::Password,
        Some(12) => Action::Totp,
        _ => return Ok(None),
    };
    let index = String::from_utf8_lossy(&out.stdout).trim().parse().ok();
    Ok(index.filter(|i| *i < items.len()).map(|i| (i, action)))
}

fn installed(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(program).is_file()))
}

// Letters as shortcuts: the default digits need Shift on some layouts, such as AZERTY.

fn fuzzel(message: &str, input: &str) -> Result<Output, String> {
    let args = [
        "--dmenu",
        "--index",
        "--only-match",
        "--minimal-lines",
        "--width=80",
        // On Sway, moving the mouse can take focus away from fuzzel, which would then close.
        "--no-exit-on-keyboard-focus-loss",
        "--override=key-bindings.custom-1=Mod1+i",
        "--override=key-bindings.custom-2=Mod1+m",
        "--override=key-bindings.custom-3=Mod1+c",
        "--mesg",
        message,
    ];
    pipe("fuzzel", &args, input)
}

fn rofi(message: &str, input: &str) -> Result<Output, String> {
    // rofi reads the message as Pango markup.
    let message = message.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let mut args = vec![
        "-dmenu",
        "-i",
        "-no-custom",
        "-format",
        "i",
        "-p",
        "waywarden",
        "-kb-custom-1",
        "Alt+i",
        "-kb-custom-2",
        "Alt+m",
        "-kb-custom-3",
        "Alt+c",
        "-mesg",
        &message,
    ];
    if gnome::running() {
        // GNOME only gives the keyboard to normal windows.
        args.extend(["-x11", "-normal-window"]);
    }
    pipe("rofi", &args, input)
}

/// Runs a program with `input` on stdin, never as an argument.
fn pipe(program: &str, args: &[&str], input: &str) -> Result<Output, String> {
    let error = |e| format!("{program}: {e}");
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(error)?;
    // A program that exits before reading everything is caught by its exit code.
    let _ = child.stdin.take().expect("stdin is piped").write_all(input.as_bytes());
    child.wait_with_output().map_err(error)
}

fn wtype(args: &[&str], input: &str) -> Result<(), String> {
    let ok = pipe("wtype", args, input)?.status.success();
    ok.then_some(()).ok_or("wtype could not type the text".into())
}

/// wtype numbers its keys in order of appearance, one per distinct character, and Chromium also reads
/// those numbers as physical keys: symbols landing on 1 (Escape) or 14 (Backspace) are lost or erase
/// the previous character. With Shift_L on 1, twelve characters per run stay on harmless keys.
fn chunks(text: &str) -> Vec<String> {
    let mut chunks = vec![String::new()];
    let mut distinct = std::collections::HashSet::new();
    for c in text.chars() {
        if distinct.len() == 12 && !distinct.contains(&c) {
            chunks.push(String::new());
            distinct.clear();
        }
        distinct.insert(c);
        chunks.last_mut().expect("never empty").push(c);
    }
    chunks
}

/// Where the user asked for the login to be typed.
pub struct Target {
    win: Window,
    a11y: Option<A11y>,
    page: Page,
    pub terminal: bool,
    /// Set on KDE, where wtype does not work.
    kde: Option<kde::Keyboard>,
}

impl Target {
    pub fn find() -> Result<Self, String> {
        let win = wait_for_window()?;
        let terminal = TERMINALS.contains(&win.app.as_str());
        let a11y = if terminal { None } else { A11y::connect().ok() };
        let page = a11y.as_ref().map(|a| a.page(&win)).unwrap_or_default();
        if page.in_toolbar {
            return Err(IN_TOOLBAR.into());
        }
        Ok(Self { win, a11y, page, terminal, kde: None })
    }

    pub fn url(&self) -> Option<&str> {
        self.page.url.as_deref()
    }

    /// Before any check: the first time, KDE opens a dialog that takes the focus.
    pub fn prepare(&mut self) -> Result<(), String> {
        if kde::running() {
            self.kde = Some(kde::Keyboard::open()?);
        }
        Ok(())
    }

    pub fn tab(&self) -> Result<(), String> {
        if gnome::running() {
            // The app takes inserted text and keys by different ways: let the text arrive first.
            sleep(Duration::from_millis(100));
            return gnome::tab(&self.win.id);
        }
        match &self.kde {
            Some(keyboard) => keyboard.type_text("\t"),
            None => wtype(&["-k", "Tab"], ""),
        }
    }

    /// Waits for the original window to regain focus, on the same site, or refuses.
    pub fn check(&self) -> Result<(), String> {
        let deadline = Instant::now() + Duration::from_millis(1500);
        loop {
            // The title may change while typing, so compare window ids.
            let win = window::focused()?.filter(|w| w.id == self.win.id);
            let same_window = win.is_some();
            let page = match (&self.a11y, &self.page.url, &win) {
                (Some(a), Some(_), Some(win)) => a.page(win),
                _ => Page::default(),
            };
            let origin = |p: &Page| p.url.as_deref().and_then(urls::origin);
            if same_window && page.in_toolbar {
                return Err(IN_TOOLBAR.into());
            }
            if same_window && origin(&page) == origin(&self.page) {
                return Ok(());
            }
            if Instant::now() > deadline {
                return Err("the window or site changed: nothing more was typed".into());
            }
            sleep(Duration::from_millis(50));
        }
    }

    /// `only_password`: refuses other fields, where the desktop tells them apart (GNOME).
    pub fn type_into(&self, text: &str, only_password: bool) -> Result<(), String> {
        refuse_control(text)?;
        self.check()?;
        // Let the menu close and hand the keyboard back to the window. KDE's keyboard also needs 50 ms.
        sleep(Duration::from_millis(150));
        self.check()?;
        if gnome::running() {
            return gnome::insert(&self.win.id, text, only_password);
        }
        if let Some(keyboard) = &self.kde {
            return keyboard.type_text(text);
        }
        for (i, chunk) in chunks(text).iter().enumerate() {
            if i > 0 {
                self.check()?;
            }
            // Shift_L takes up the first keycode, which is Escape on a real keyboard.
            wtype(&["-k", "Shift_L", "-d", "5", "-"], chunk)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunks_have_at_most_twelve_distinct_characters() {
        assert_eq!(chunks("aabbccddeeffgghhiijjkkll"), ["aabbccddeeffgghhiijjkkll"]);
        assert_eq!(chunks("abcdefghijklma"), ["abcdefghijkl", "ma"]);
        let text = "Made-up-é€@#{}\\1 !\"$%&()*+,./:;<=>?[]^_`|~";
        assert_eq!(chunks(text).concat(), text);
    }
}

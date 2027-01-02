//! macOS: a program that stays in the background, waits for Control+Option+P and fills web pages.

mod ax;
mod hotkey;
mod menu;

use crate::{fill, refuse_control, report, urls};
use ax::Cf;
pub use menu::menu;
use std::{
    env, fs,
    io::{IsTerminal, stderr},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

const NAME: &str = "io.github.jahroots.waywarden";
const NOT_ALLOWED: &str =
    "not allowed by macOS: turn on waywarden in System Settings → Privacy & Security → Accessibility";

/// The browser says which field is a password field: a password goes nowhere else.
pub const CHECKS_FIELD: bool = true;

pub fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => {
            if !ax::trusted(true) {
                return Err(NOT_ALLOWED.into());
            }
            menu::start();
            fill()
        }
        ["start"] => start(),
        ["stop"] => stop(),
        ["serve"] => serve(),
        _ => Err("usage: waywarden [start|stop]".into()),
    }
}

/// An alert, because macOS can hide notifications without a word.
pub fn notify(error: &str) {
    if stderr().is_terminal() {
        return;
    }
    let script = [
        "-e", "on run argv",
        "-e", "display alert \"waywarden\" message (item 1 of argv) giving up after 15",
        "-e", "end run",
    ];
    let _ = Command::new("/usr/bin/osascript").args(script).arg(error).stdout(Stdio::null()).status();
}

fn serve() -> Result<(), String> {
    // Waits: launchd would start a program that leaves again and again, each time with a request.
    if !ax::trusted(true) {
        eprintln!("waywarden: {NOT_ALLOWED}");
        while !ax::trusted(false) {
            sleep(Duration::from_secs(2));
        }
    }
    menu::start();
    hotkey::register().map_err(|e| format!("cannot use Control+Option+P (error {e})"))?;
    eprintln!("waywarden: ready, press Control+Option+P");
    loop {
        menu::pump(Duration::from_secs(1));
        if hotkey::pressed() {
            let filled = if ax::trusted(false) { fill() } else { Err(NOT_ALLOWED.into()) };
            if let Err(e) = filled {
                report(&e);
            }
            hotkey::pressed(); // pressed again in the meantime
        }
    }
}

fn agent() -> Result<(PathBuf, String), String> {
    let home = env::var("HOME").map_err(|_| "HOME is not set")?;
    let out = Command::new("/usr/bin/id").arg("-u").output().map_err(|e| format!("id: {e}"))?;
    let domain = format!("gui/{}", String::from_utf8_lossy(&out.stdout).trim());
    Ok((Path::new(&home).join(format!("Library/LaunchAgents/{NAME}.plist")), domain))
}

fn launchctl(args: &[&str]) -> bool {
    let command = Command::new("/bin/launchctl").args(args).stdout(Stdio::null()).stderr(Stdio::null()).status();
    command.is_ok_and(|s| s.success())
}

/// Starts waywarden now and each time the user logs in.
fn start() -> Result<(), String> {
    let path = env::var("PATH").unwrap_or_default();
    if !env::split_paths(&path).any(|dir| dir.join("rbw").is_file()) {
        return Err("install rbw first: brew install rbw pinentry-mac".into());
    }
    let program = env::current_exe().map_err(|e| format!("cannot find this program: {e}"))?;
    let program = program.to_str().ok_or("the path of this program is not readable")?;
    let (file, domain) = agent()?;
    fs::create_dir_all(file.parent().expect("has a folder")).map_err(|e| format!("LaunchAgents: {e}"))?;
    fs::write(&file, plist(program, &path)).map_err(|e| format!("{}: {e}", file.display()))?;

    launchctl(&["bootout", &format!("{domain}/{NAME}")]);
    // launchd can need a moment to let go of the one before.
    for _ in 0..20 {
        if launchctl(&["bootstrap", &domain, &file.to_string_lossy()]) {
            println!("waywarden is running: press Control+Option+P in a web page.");
            println!("macOS asks for the Accessibility permission the first time, and may ask again after an update.");
            return Ok(());
        }
        sleep(Duration::from_millis(250));
    }
    Err(format!("launchd did not accept {}", file.display()))
}

fn stop() -> Result<(), String> {
    let (file, domain) = agent()?;
    let stopped = launchctl(&["bootout", &format!("{domain}/{NAME}")]);
    if file.exists() {
        fs::remove_file(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    }
    println!("{}", if stopped { "waywarden is stopped." } else { "waywarden was not running." });
    Ok(())
}

/// The PATH of the terminal goes along: launchd's own does not know Homebrew, so neither rbw nor pinentry.
fn plist(program: &str, path: &str) -> String {
    let escape = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let (program, path) = (escape(program), escape(path));
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>{NAME}</string>
  <key>ProgramArguments</key><array><string>{program}</string><string>serve</string></array>
  <key>EnvironmentVariables</key><dict><key>PATH</key><string>{path}</string></dict>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><dict><key>Crashed</key><true/></dict>
  <key>ProcessType</key><string>Interactive</string>
</dict>
</plist>
"#
    )
}

/// The web page where the user asked for the login to be typed.
pub struct Target {
    app: Cf,
    window: Cf,
    url: Option<String>,
    pub terminal: bool,
}

/// The focused text field, when it is in a web page.
struct Field {
    url: Option<String>,
    is_password: bool,
}

fn field(app: &Cf) -> Option<Field> {
    let element = ax::get(app, "AXFocusedUIElement")?;
    let role = ax::text(&element, "AXRole");
    if !["AXTextField", "AXTextArea", "AXComboBox"].contains(&role.as_str()) {
        return None;
    }
    let page = ax::page_of(&element)?;
    let url = Some(ax::text(&page, "AXURL")).filter(|u| u.starts_with("https://") || u.starts_with("http://"));
    Some(Field { url, is_password: ax::text(&element, "AXSubrole") == "AXSecureTextField" })
}

impl Target {
    pub fn find() -> Result<Self, String> {
        let app = ax::app(ax::front_pid().ok_or("no focused window")?);
        let start = Instant::now();
        let mut asked = false;
        loop {
            let window = ax::get(&app, "AXFocusedWindow");
            if let (Some(window), Some(Field { url, .. })) = (window, field(&app)) {
                return Ok(Self { app, window, url, terminal: false });
            }
            if !asked {
                // Chrome only describes its pages when asked to, and needs a moment.
                ax::set_true(&app, "AXManualAccessibility");
                ax::set_true(&app, "AXEnhancedUserInterface");
                asked = true;
            }
            if start.elapsed() > Duration::from_millis(600) {
                if ax::get(&app, "AXFocusedWindow").is_some_and(ax::has_page) {
                    return Err("click the field to fill first".into());
                }
                if start.elapsed() > Duration::from_secs(4) {
                    return Err("no web page in this window: only browsers can be filled on macOS".into());
                }
            }
            sleep(Duration::from_millis(50));
        }
    }

    pub fn url(&self) -> Option<&str> {
        self.url.as_deref()
    }

    /// Gives the keyboard back to the browser: this program can have become the active one.
    pub fn prepare(&mut self) -> Result<(), String> {
        ax::set_true(&self.app, "AXFrontmost");
        Ok(())
    }

    pub fn tab(&self) -> Result<(), String> {
        ax::press_tab();
        Ok(())
    }

    /// Waits for a field of the same window and site to have the keyboard, or refuses.
    pub fn check(&self) -> Result<(), String> {
        self.wait_for(Duration::from_millis(1500), |_| true)
            .then_some(())
            .ok_or("the window, site or field changed: nothing more was typed".into())
    }

    fn wait_for(&self, time: Duration, wanted: impl Fn(&Field) -> bool) -> bool {
        let start = Instant::now();
        loop {
            let origin = |url: &Option<String>| url.as_deref().and_then(urls::origin);
            if !menu::active()
                && ax::is_true(&self.app, "AXFrontmost")
                && ax::get(&self.app, "AXFocusedWindow").is_some_and(|w| w == self.window)
                && field(&self.app).is_some_and(|f| origin(&f.url) == origin(&self.url) && wanted(&f))
            {
                return true;
            }
            if start.elapsed() > time {
                return false;
            }
            menu::pump(Duration::from_millis(20));
        }
    }

    /// `only_password`: refuses other fields.
    pub fn type_into(&self, text: &str, only_password: bool) -> Result<(), String> {
        refuse_control(text)?;
        self.check()?;
        // A browser can need a moment to give the keyboard to the field it names.
        sleep(Duration::from_millis(100));
        self.check()?;
        // Safari can take a second to work through what was typed before.
        if only_password && !self.wait_for(Duration::from_secs(3), |f| f.is_password) {
            return Err("this is not a password field: the password was not typed".into());
        }
        ax::type_text(text);
        Ok(())
    }
}

#[test]
fn agent_file_escapes_paths() {
    let file = plist("/a & b/waywarden", "/x:</string>");
    assert!(file.contains("<string>/a &amp; b/waywarden</string><string>serve</string>"));
    assert!(file.contains("<string>/x:&lt;/string&gt;</string>"));
}

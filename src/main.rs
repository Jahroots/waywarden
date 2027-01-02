//! Fills a Bitwarden login into the focused window: Linux (Sway, Hyprland, niri, KDE, GNOME) and macOS.

#[cfg(target_os = "linux")]
mod gnome;
#[cfg(target_os = "linux")]
mod kde;
#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "macos/mod.rs"]
mod platform;
mod urls;
mod vault;
#[cfg(target_os = "linux")]
mod window;

use platform::{Target, menu};
use std::{process::ExitCode, thread::sleep, time::Duration};

#[derive(Clone, Copy)]
enum Action {
    /// Username, Tab, password. Only the password when there is no username.
    Both,
    User,
    Password,
    Totp,
}

fn main() -> ExitCode {
    match platform::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            report(&e);
            ExitCode::FAILURE
        }
    }
}

fn report(error: &str) {
    eprintln!("waywarden: {error}");
    platform::notify(error);
}

/// Offers the logins for the focused window, then types the chosen one.
fn fill() -> Result<(), String> {
    let mut target = Target::find()?;
    let terminal = target.terminal;
    let Some((id, secret, action)) = choose(target.url(), terminal)? else { return Ok(()) };
    target.prepare()?;
    let user = || secret.user.as_deref().ok_or("this login has no username");
    let password = || secret.password.as_deref().ok_or("this login has no password");
    match action {
        Action::User | Action::Totp if terminal => Err("only the password can be typed into a terminal".into()),
        Action::User => target.type_into(user()?, false),
        Action::Totp if !secret.has_totp => Err("this login has no 2FA code".into()),
        Action::Totp => target.type_into(&vault::totp(&id)?, false),
        Action::Both if !terminal && secret.user.is_some() => {
            let password = password()?;
            target.type_into(user()?, false)?;
            target.check()?;
            target.tab()?;
            sleep(Duration::from_millis(100));
            target.type_into(password, true)
        }
        Action::Both | Action::Password => target.type_into(password()?, platform::CHECKS_FIELD),
    }
}

/// A newline would submit the form or run the command.
fn refuse_control(text: &str) -> Result<(), String> {
    match text.contains(char::is_control) {
        true => Err("this value contains a control character: refusing to type it".into()),
        false => Ok(()),
    }
}

fn choose(url: Option<&str>, terminal: bool) -> Result<Option<(String, vault::Secret, Action)>, String> {
    let entries = vault::logins()?;
    let label = |e: &vault::Entry| if e.user.is_empty() { e.name.clone() } else { format!("{} — {}", e.name, e.user) };

    let message = match url {
        None if terminal => "Make sure the prompt hides what you type.".to_string(),
        None => "Address not verified: check the site or app yourself.".to_string(),
        Some(url) => {
            let mut found = Vec::new();
            for e in entries.iter().filter(|e| e.uris.iter().any(|u| urls::may_match(u, url))) {
                let secret = vault::secret(&e.id)?;
                if secret.uris.iter().any(|(u, mode)| urls::matches(u, *mode, url)) {
                    found.push((e, secret));
                }
            }
            let host = urls::origin(url).map(|o| o.host).unwrap_or_default();
            if !found.is_empty() {
                let labels: Vec<_> = found.iter().map(|(e, _)| label(e)).collect();
                let Some((i, action)) = menu(&host, &labels, terminal)? else { return Ok(None) };
                let (entry, secret) = found.swap_remove(i);
                return Ok(Some((entry.id.clone(), secret, action)));
            }
            format!("⚠ No login for {host}\nNot in your vault, or a phishing site.")
        }
    };
    let labels: Vec<_> = entries.iter().map(label).collect();
    let Some((i, action)) = menu(&message, &labels, terminal)? else { return Ok(None) };
    Ok(Some((entries[i].id.clone(), vault::secret(&entries[i].id)?, action)))
}

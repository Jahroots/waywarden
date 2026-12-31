//! Remplit un identifiant Bitwarden dans la fenêtre active (Sway, Hyprland, niri).

mod urls;
mod vault;
mod window;

use std::{
    io::Write,
    process::{Command, ExitCode, Output, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};
use window::{A11y, Page, Window};

/// Dans un terminal, on ne tape que le mot de passe.
const TERMINALS: &[&str] = &[
    "foot", "footclient", "kitty", "Alacritty", "com.mitchellh.ghostty", "org.wezfurlong.wezterm", "org.kde.konsole",
    "XTerm",
];

/// Lanceurs qui sont de vraies fenêtres et gardent le focus un instant après avoir lancé waywarden.
/// Les autres (rofi, walker, fuzzel…) sont des surfaces que les compositeurs ne listent pas.
const LAUNCHERS: &[&str] = &["lookapp"];

enum Action {
    /// Identifiant, Tab, mot de passe. Seulement le mot de passe s'il n'y a pas d'identifiant.
    Both,
    User,
    Password,
    Totp,
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("waywarden : {e}");
            let _ = Command::new("notify-send").args(["-a", "waywarden", "Bitwarden", &e]).status();
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    // Un second appui sur le raccourci ne doit pas ouvrir un second menu.
    let dir = std::env::var("XDG_RUNTIME_DIR").map_err(|_| "XDG_RUNTIME_DIR n'est pas défini")?;
    let lock = std::fs::File::create(format!("{dir}/waywarden.lock")).map_err(|e| format!("verrou : {e}"))?;
    if lock.try_lock().is_err() {
        return Ok(());
    }

    let win = wait_for_window()?;
    let terminal = TERMINALS.contains(&win.app.as_str());
    let a11y = if terminal { None } else { A11y::connect().ok() };
    let page = a11y.as_ref().map(|a| a.page(&win)).unwrap_or_default();
    if page.in_toolbar {
        return Err(IN_TOOLBAR.into());
    }
    let target = Target { win, a11y, page };

    let Some((id, secret, action)) = choose(target.page.url.as_deref(), terminal)? else { return Ok(()) };
    let user = || secret.user.as_deref().ok_or("cet identifiant n'a pas de nom d'utilisateur");
    let password = || secret.password.as_deref().ok_or("cet identifiant n'a pas de mot de passe");
    match action {
        Action::User | Action::Totp if terminal => {
            Err("dans un terminal, seul le mot de passe peut être saisi".into())
        }
        Action::User => target.type_text(user()?),
        Action::Totp if !secret.has_totp => Err("cet identifiant n'a pas de code 2FA".into()),
        Action::Totp => target.type_text(&vault::totp(&id)?),
        Action::Both if !terminal && secret.user.is_some() => {
            let password = password()?;
            target.type_text(user()?)?;
            target.check()?;
            wtype(&["-k", "Tab"], "")?;
            sleep(Duration::from_millis(100));
            target.type_text(password)
        }
        Action::Both | Action::Password => target.type_text(password()?),
    }
}

/// Lancé depuis un lanceur, il faut attendre que celui-ci se ferme.
fn wait_for_window() -> Result<Window, String> {
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        match window::focused()? {
            Some(win) if !LAUNCHERS.contains(&win.app.as_str()) => return Ok(win),
            _ if Instant::now() > deadline => return Err("aucune fenêtre active".into()),
            _ => sleep(Duration::from_millis(50)),
        }
    }
}

const IN_TOOLBAR: &str = "le curseur est dans la barre du navigateur : clique d'abord dans le champ à remplir";

fn choose(url: Option<&str>, terminal: bool) -> Result<Option<(String, vault::Secret, Action)>, String> {
    let entries = vault::logins()?;
    let label = |e: &vault::Entry| if e.user.is_empty() { e.name.clone() } else { format!("{} — {}", e.name, e.user) };

    let message = match url {
        None if terminal => "Vérifie que l'invite masque la saisie.".to_string(),
        None => "Adresse non vérifiée : contrôle toi-même le site ou l'application.".to_string(),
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
            format!("⚠ Aucun identifiant pour {host}\nSite absent du coffre, ou hameçonnage.")
        }
    };
    let labels: Vec<_> = entries.iter().map(label).collect();
    let Some((i, action)) = menu(&message, &labels, terminal)? else { return Ok(None) };
    Ok(Some((entries[i].id.clone(), vault::secret(&entries[i].id)?, action)))
}

/// Affiche les identifiants et renvoie l'indice et l'action choisis, ou `None` en cas d'annulation.
fn menu(message: &str, items: &[String], terminal: bool) -> Result<Option<(usize, Action)>, String> {
    let lines: Vec<String> = items.iter().map(|s| s.replace(char::is_control, " ")).collect();
    let keys = if terminal {
        "Entrée : mot de passe"
    } else {
        "Entrée : tout · Alt+i : identifiant · Alt+m : mot de passe · Alt+c : code 2FA"
    };
    let message = format!("{message}\n{keys}");
    let input = lines.join("\n");
    let choice = std::env::var("WAYWARDEN_MENU").unwrap_or_default();
    let out = match choice.as_str() {
        "fuzzel" => fuzzel(&message, &input),
        "rofi" => rofi(&message, &input),
        "" if installed("fuzzel") => fuzzel(&message, &input),
        "" if installed("rofi") => rofi(&message, &input),
        "" => Err("il faut installer fuzzel ou rofi".into()),
        _ => Err("WAYWARDEN_MENU doit valoir fuzzel ou rofi".into()),
    }?;
    // Mêmes codes pour fuzzel et rofi.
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

// Des lettres pour les raccourcis : les chiffres par défaut demandent Maj en AZERTY.

fn fuzzel(message: &str, input: &str) -> Result<Output, String> {
    let args = [
        "--dmenu",
        "--index",
        "--only-match",
        "--minimal-lines",
        "--width=80",
        // Sous Sway, un mouvement de souris peut retirer le focus à fuzzel, qui se fermerait.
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
    // rofi lit le message comme du balisage Pango.
    let message = message.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let args = [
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
    pipe("rofi", &args, input)
}

/// Lance un programme en lui passant `input` par l'entrée standard, jamais en argument.
fn pipe(program: &str, args: &[&str], input: &str) -> Result<Output, String> {
    let error = |e| format!("{program} : {e}");
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(error)?;
    // Un programme qui se ferme sans tout lire est signalé par son code de sortie.
    let _ = child.stdin.take().expect("stdin redirigé").write_all(input.as_bytes());
    child.wait_with_output().map_err(error)
}

fn wtype(args: &[&str], input: &str) -> Result<(), String> {
    let ok = pipe("wtype", args, input)?.status.success();
    ok.then_some(()).ok_or("wtype n'a pas pu saisir le texte".into())
}

/// Là où l'utilisateur a demandé la saisie.
struct Target {
    win: Window,
    a11y: Option<A11y>,
    page: Page,
}

impl Target {
    /// Attend que la fenêtre d'origine retrouve le focus, sur le même site, sinon refuse.
    fn check(&self) -> Result<(), String> {
        let deadline = Instant::now() + Duration::from_millis(1500);
        loop {
            // Le titre peut changer pendant la saisie : on compare l'identifiant de la fenêtre.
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
                return Err("la fenêtre ou le site a changé : rien de plus n'a été saisi".into());
            }
            sleep(Duration::from_millis(50));
        }
    }

    fn type_text(&self, text: &str) -> Result<(), String> {
        // Un retour à la ligne validerait le formulaire ou la commande.
        if text.contains(char::is_control) {
            return Err("cette valeur contient un caractère de contrôle : saisie refusée".into());
        }
        self.check()?;
        // Laisse le menu se fermer et rendre le clavier à la fenêtre.
        sleep(Duration::from_millis(150));
        self.check()?;
        wtype(&["-d", "5", "-"], text)
    }
}

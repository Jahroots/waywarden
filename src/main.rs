//! Remplit un identifiant Bitwarden dans la fenêtre active de Sway.

mod urls;
mod vault;
mod window;

use std::{
    io::Write,
    process::{Command, ExitCode, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};
use window::{A11y, Page, Window};

/// Dans un terminal, on ne tape que le mot de passe.
const TERMINALS: &[&str] = &[
    "foot", "footclient", "kitty", "Alacritty", "com.mitchellh.ghostty", "org.wezfurlong.wezterm", "org.kde.konsole",
    "XTerm",
];

#[derive(Clone, Copy)]
enum Action {
    Both,
    User,
    Password,
    Totp,
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("bw-fill : {e}");
            let _ = Command::new("notify-send").args(["-a", "bw-fill", "Bitwarden", &e]).status();
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    // Un second appui sur le raccourci ne doit pas ouvrir un second menu.
    let dir = std::env::var("XDG_RUNTIME_DIR").map_err(|_| "XDG_RUNTIME_DIR n'est pas défini")?;
    let lock = std::fs::File::create(format!("{dir}/bw-fill.lock")).map_err(|e| format!("verrou : {e}"))?;
    if lock.try_lock().is_err() {
        return Ok(());
    }

    let win = window::focused().ok_or("aucune fenêtre active")?;
    let terminal = TERMINALS.contains(&win.app.as_str());
    let a11y = if terminal { None } else { A11y::connect().ok() };
    let page = a11y.as_ref().map(|a| a.page(&win)).unwrap_or_default();
    if page.in_toolbar {
        return Err(IN_TOOLBAR.into());
    }
    let target = Target { win, a11y, page };

    let Some((id, secret)) = choose_entry(target.page.url.as_deref())? else { return Ok(()) };
    let Some(action) = choose_action(&secret, terminal)? else { return Ok(()) };

    let missing = "cet identifiant est incomplet";
    match action {
        Action::User => target.type_text(secret.user.as_deref().ok_or(missing)?),
        Action::Password => target.type_text(secret.password.as_deref().ok_or(missing)?),
        Action::Totp => target.type_text(&vault::totp(&id)?),
        Action::Both => {
            target.type_text(secret.user.as_deref().ok_or(missing)?)?;
            target.check()?;
            wtype(&["-k", "Tab"], "")?;
            sleep(Duration::from_millis(100));
            target.type_text(secret.password.as_deref().ok_or(missing)?)
        }
    }
}

const IN_TOOLBAR: &str = "le curseur est dans la barre du navigateur : clique d'abord dans le champ à remplir";

fn choose_entry(url: Option<&str>) -> Result<Option<(String, vault::Secret)>, String> {
    let entries = vault::logins()?;
    let label = |e: &vault::Entry| if e.user.is_empty() { e.name.clone() } else { format!("{} — {}", e.name, e.user) };

    let message = match url {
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
                let picked = menu(&host, &labels)?;
                return Ok(picked.map(|i| found.swap_remove(i)).map(|(e, s)| (e.id.clone(), s)));
            }
            format!("⚠ Aucun identifiant pour {host}\nSite absent du coffre, ou hameçonnage.")
        }
    };
    let labels: Vec<_> = entries.iter().map(label).collect();
    let Some(i) = menu(&message, &labels)? else { return Ok(None) };
    Ok(Some((entries[i].id.clone(), vault::secret(&entries[i].id)?)))
}

fn choose_action(s: &vault::Secret, terminal: bool) -> Result<Option<Action>, String> {
    let (user, password) = (s.user.is_some() && !terminal, s.password.is_some());
    let actions: Vec<_> = [
        (user && password, Action::Both, "Identifiant + mot de passe"),
        (user, Action::User, "Identifiant"),
        (password, Action::Password, "Mot de passe"),
        (s.has_totp && !terminal, Action::Totp, "Code 2FA"),
    ]
    .into_iter()
    .filter(|a| a.0)
    .collect();
    if actions.is_empty() {
        return Err("cet identifiant ne contient rien à saisir".into());
    }
    let labels: Vec<_> = actions.iter().map(|a| a.2.to_string()).collect();
    let message = if terminal { "Vérifie que l'invite masque la saisie." } else { "Que faut-il saisir ?" };
    Ok(menu(message, &labels)?.map(|i| actions[i].1))
}

/// Affiche une liste et renvoie l'indice choisi, ou `None` si l'utilisateur annule.
fn menu(message: &str, items: &[String]) -> Result<Option<usize>, String> {
    let lines: Vec<String> = items.iter().map(|s| s.replace(char::is_control, " ")).collect();
    // Sous Sway, un mouvement de souris peut retirer le focus à fuzzel, qui se fermerait.
    let keep = "--no-exit-on-keyboard-focus-loss";
    let args = ["--dmenu", "--index", "--only-match", "--minimal-lines", "--width=60", keep, "--mesg", message];
    let out = pipe("fuzzel", &args, &lines.join("\n"))?;
    let index = String::from_utf8_lossy(&out.stdout).trim().parse().ok();
    Ok(index.filter(|i| out.status.success() && *i < items.len()))
}

/// Lance un programme en lui passant `input` par l'entrée standard, jamais en argument.
fn pipe(program: &str, args: &[&str], input: &str) -> Result<std::process::Output, String> {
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
            let win = window::focused().filter(|w| w.id == self.win.id);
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

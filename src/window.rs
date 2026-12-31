//! Fenêtre active (Sway, Hyprland, niri) et page affichée (AT-SPI, l'accessibilité de Linux).

use serde_json::Value;
use std::{collections::HashMap, collections::VecDeque, process::Command, time::Duration};
use zbus::{Connection, Message, OwnedObjectPath, Variant, block_on, connection::Builder};

pub struct Window {
    /// Opaque : un nombre sous Sway et niri, une adresse sous Hyprland.
    pub id: String,
    pub pid: u32,
    pub app: String,
    pub title: String,
}

type Parser = fn(&Value) -> Option<Window>;

/// Variable d'environnement du compositeur, commande qui décrit la fenêtre active, lecture du JSON.
const COMPOSITORS: &[(&str, &[&str], Parser)] = &[
    ("SWAYSOCK", &["swaymsg", "-r", "-t", "get_tree"], find_focused),
    ("HYPRLAND_INSTANCE_SIGNATURE", &["hyprctl", "-j", "activewindow"], hyprland),
    ("NIRI_SOCKET", &["niri", "msg", "-j", "focused-window"], niri),
];

/// `Ok(None)` : aucune fenêtre n'a le focus, par exemple quand un menu est ouvert.
pub fn focused() -> Result<Option<Window>, String> {
    for (var, command, parse) in COMPOSITORS {
        // Une variable peut survivre à sa session : on passe au suivant si la commande échoue.
        if std::env::var_os(var).is_some()
            && let Ok(out) = Command::new(command[0]).args(&command[1..]).output()
            && out.status.success()
            && let Ok(json) = serde_json::from_slice(&out.stdout)
        {
            return Ok(parse(&json));
        }
    }
    Err("compositeur non pris en charge : il faut Sway, Hyprland ou niri".into())
}

fn window(id: String, node: &Value, app: &Value, title: &Value) -> Option<Window> {
    Some(Window {
        id,
        pid: node["pid"].as_u64()?.try_into().ok()?,
        app: app.as_str().unwrap_or_default().to_string(),
        title: title.as_str().unwrap_or_default().to_string(),
    })
}

fn hyprland(w: &Value) -> Option<Window> {
    window(w["address"].as_str()?.to_string(), w, &w["class"], &w["title"])
}

fn niri(w: &Value) -> Option<Window> {
    window(w["id"].as_u64()?.to_string(), w, &w["app_id"], &w["title"])
}

fn find_focused(node: &Value) -> Option<Window> {
    if node["focused"] == true && node["pid"].is_u64() {
        let app = if node["app_id"].is_string() { &node["app_id"] } else { &node["window_properties"]["class"] };
        return window(node["id"].as_u64()?.to_string(), node, app, &node["name"]);
    }
    ["nodes", "floating_nodes"]
        .iter()
        .filter_map(|k| node[k].as_array())
        .flatten()
        .find_map(find_focused)
}

const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
const DOCUMENT_WEB: u32 = 95;
const ACTIVE: u32 = 1;
const EDITABLE: u32 = 7;
const FOCUSED: u32 = 12;
const SHOWING: u32 = 25;
/// Au-delà, l'arbre est anormal : mieux vaut passer en recherche manuelle.
const MAX_NODES: usize = 3000;

type Node = (String, OwnedObjectPath);

#[derive(Default)]
pub struct Page {
    /// URL, seulement si une unique page web est visible dans la fenêtre.
    pub url: Option<String>,
    /// Le curseur est dans l'interface du navigateur (barre d'adresse, recherche).
    pub in_toolbar: bool,
}

pub struct A11y(Connection);

impl A11y {
    pub fn connect() -> zbus::Result<Self> {
        let timeout = Duration::from_secs(1);
        block_on(async {
            let session = Builder::session().method_timeout(timeout).build().await?;
            let bus = "org.a11y.Bus";
            let reply = session.call_method(Some(bus), "/org/a11y/bus", Some(bus), "GetAddress", &()).await?;
            let address: String = reply.body().deserialize()?;
            Ok(Self(Builder::address(address.as_str()).method_timeout(timeout).build().await?))
        })
    }

    fn call(&self, (dest, path): &Node, interface: &str, method: &str) -> zbus::Result<Message> {
        block_on(self.0.call_method(Some(dest.as_str()), path, Some(interface), method, &()))
    }

    fn children(&self, node: &Node) -> zbus::Result<Vec<Node>> {
        self.call(node, ACCESSIBLE, "GetChildren")?.body().deserialize()
    }

    fn name(&self, (dest, path): &Node) -> zbus::Result<String> {
        let properties = Some("org.freedesktop.DBus.Properties");
        let reply =
            block_on(self.0.call_method(Some(dest.as_str()), path, properties, "Get", &(ACCESSIBLE, "Name")))?;
        let body = reply.body();
        let name: Variant = body.deserialize()?;
        Ok(String::try_from(name)?)
    }

    fn role(&self, node: &Node) -> zbus::Result<u32> {
        self.call(node, ACCESSIBLE, "GetRole")?.body().deserialize()
    }

    fn has(&self, node: &Node, states: &[u32]) -> bool {
        let bits: Vec<u32> =
            self.call(node, ACCESSIBLE, "GetState").and_then(|m| m.body().deserialize()).unwrap_or_default();
        states.iter().all(|s| bits.get((s / 32) as usize).is_some_and(|b| b & (1 << (s % 32)) != 0))
    }

    fn url(&self, node: &Node) -> zbus::Result<Option<String>> {
        let mut attrs: HashMap<String, String> =
            self.call(node, "org.a11y.atspi.Document", "GetAttributes")?.body().deserialize()?;
        Ok(attrs.remove("DocURL").or_else(|| attrs.remove("URI")))
    }

    fn pid(&self, dest: &str) -> zbus::Result<u32> {
        let bus = "org.freedesktop.DBus";
        block_on(self.0.call_method(Some(bus), "/org/freedesktop/DBus", Some(bus), "GetConnectionUnixProcessID", &dest))?
            .body()
            .deserialize()
    }

    /// Page affichée dans `win`. Toute erreur donne une page sans URL.
    pub fn page(&self, win: &Window) -> Page {
        // Le navigateur signale sa fenêtre active un peu après Sway.
        for _ in 0..10 {
            match self.read_page(win) {
                Ok(Some(page)) => return page,
                Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                Err(_) => break,
            }
        }
        Page::default()
    }

    /// `None` si l'application est connue mais qu'aucune de ses fenêtres n'est encore active.
    fn read_page(&self, win: &Window) -> zbus::Result<Option<Page>> {
        let root = (
            "org.a11y.atspi.Registry".to_string(),
            OwnedObjectPath::try_from("/org/a11y/atspi/accessible/root").expect("chemin valide"),
        );
        let mut frames = Vec::new();
        for app in self.children(&root)? {
            if self.pid(&app.0).is_ok_and(|pid| same_app(pid, win.pid)) {
                frames.extend(self.children(&app)?);
            }
        }
        // Chromium crée une fenêtre à part pour ses suggestions, et n'en déclare parfois aucune
        // active : le titre donné par Sway départage, puis l'état ACTIVE si des titres sont égaux.
        if frames.len() > 1 {
            let titled = |f: &&Node| self.name(f).is_ok_and(|name| name == win.title);
            let same_title: Vec<Node> = frames.iter().filter(titled).cloned().collect();
            if !same_title.is_empty() {
                frames = same_title;
            }
        }
        if frames.len() > 1 {
            frames.retain(|frame| self.has(frame, &[ACTIVE]));
            if frames.is_empty() {
                return Ok(None);
            }
        }
        let mut queue = VecDeque::from(frames);
        let (mut urls, mut in_toolbar, mut seen) = (Vec::new(), false, 0);
        while let Some(node) = queue.pop_front() {
            seen += 1;
            if seen > MAX_NODES {
                return Ok(Some(Page::default()));
            }
            // Un nœud peut disparaître pendant le parcours.
            let Ok(role) = self.role(&node) else { continue };
            if role == DOCUMENT_WEB {
                // On ne descend pas dans la page : les iframes ne comptent pas.
                if self.has(&node, &[SHOWING]) {
                    // Les pages internes de Chromium n'ont pas d'URL lisible.
                    urls.extend(self.url(&node).ok().flatten());
                }
                continue;
            }
            in_toolbar |= self.has(&node, &[FOCUSED, EDITABLE]);
            queue.extend(self.children(&node).unwrap_or_default());
        }
        urls.retain(|u| u.starts_with("https://") || u.starts_with("http://"));
        // Plusieurs pages côte à côte : impossible de savoir laquelle recevra la saisie.
        let url = if urls.len() == 1 { urls.pop() } else { None };
        Ok(Some(Page { url, in_toolbar }))
    }
}

/// Même processus, ou même bac à sable Flatpak (AT-SPI y voit le PID du proxy D-Bus).
fn same_app(a: u32, b: u32) -> bool {
    let cgroup = |pid| std::fs::read_to_string(format!("/proc/{pid}/cgroup")).ok();
    a == b || matches!((cgroup(a), cgroup(b)), (Some(x), Some(y)) if x == y && x.contains("/app-flatpak-"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn finds_focused_window() {
        let tree = json!({"id": 1, "focused": false, "nodes": [
            {"id": 2, "focused": false, "pid": 10, "app_id": "foot", "nodes": []},
            {"id": 3, "focused": false, "nodes": [], "floating_nodes": [
                {"id": 4, "focused": true, "pid": 11, "app_id": null, "name": "T", "window_properties": {"class": "X"}}]}]});
        let w = find_focused(&tree).unwrap();
        assert_eq!((w.id.as_str(), w.pid, w.app.as_str(), w.title.as_str()), ("4", 11, "X", "T"));
        // Un espace de travail vide a le focus mais pas de PID.
        assert!(find_focused(&json!({"id": 1, "focused": true, "nodes": []})).is_none());
    }

    #[test]
    fn parses_hyprland_and_niri() {
        let w = hyprland(&json!({"address": "0x5f", "pid": 7, "class": "firefox", "title": "T"})).unwrap();
        assert_eq!((w.id.as_str(), w.pid, w.app.as_str(), w.title.as_str()), ("0x5f", 7, "firefox", "T"));
        // Bureau vide, puis fenêtre XWayland sans PID connu.
        assert!(hyprland(&json!({})).is_none());
        assert!(hyprland(&json!({"address": "0x5f", "pid": -1})).is_none());

        let w = niri(&json!({"id": 3, "pid": 7, "app_id": "firefox", "title": "T", "is_focused": true})).unwrap();
        assert_eq!((w.id.as_str(), w.pid, w.app.as_str(), w.title.as_str()), ("3", 7, "firefox", "T"));
        assert!(niri(&Value::Null).is_none());
    }
}

//! Fenêtre active (Sway) et page affichée (AT-SPI, l'accessibilité de Linux).

use serde_json::Value;
use std::{collections::HashMap, collections::VecDeque, process::Command, time::Duration};
use zbus::{Connection, Message, OwnedObjectPath, Variant, block_on, connection::Builder};

pub struct Window {
    pub id: u64,
    pub pid: u32,
    pub app: String,
    pub title: String,
}

pub fn focused() -> Option<Window> {
    let out = Command::new("swaymsg").args(["-r", "-t", "get_tree"]).output().ok()?;
    find_focused(&serde_json::from_slice(&out.stdout).ok()?)
}

fn find_focused(node: &Value) -> Option<Window> {
    if node["focused"] == true && node["pid"].is_u64() {
        let app = node["app_id"].as_str().or(node["window_properties"]["class"].as_str());
        return Some(Window {
            id: node["id"].as_u64()?,
            pid: node["pid"].as_u64()? as u32,
            app: app.unwrap_or_default().to_string(),
            title: node["name"].as_str().unwrap_or_default().to_string(),
        });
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
        assert_eq!((w.id, w.pid, w.app.as_str(), w.title.as_str()), (4, 11, "X", "T"));
        // Un espace de travail vide a le focus mais pas de PID.
        assert!(find_focused(&json!({"id": 1, "focused": true, "nodes": []})).is_none());
    }
}

//! GNOME: everything goes through our own extension, in assets/gnome-extension.

use serde_json::Value;
use std::time::Duration;
use zbus::{DynamicType, block_on, connection::Builder, export::serde::Serialize};

pub fn running() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.split(':').any(|d| d == "GNOME"))
}

fn call(method: &str, body: &(impl Serialize + DynamicType)) -> Result<String, String> {
    block_on(async {
        let conn = Builder::session().method_timeout(Duration::from_secs(2)).build().await?;
        let interface = Some("org.waywarden.Shell");
        let reply = conn.call_method(Some("org.gnome.Shell"), "/org/waywarden/Shell", interface, method, body).await?;
        reply.body().deserialize()
    })
    .map_err(|e: zbus::Error| format!("turn on the Waywarden extension in GNOME ({e})"))
}

/// JSON description of the focused window, `null` when there is none.
pub fn active_window() -> Result<Value, String> {
    serde_json::from_str(&call("ActiveWindow", &())?).map_err(|e| format!("GNOME extension: {e}"))
}

/// Types into `window` only, and with `only_password` into a password field only.
pub fn insert(window: &str, text: &str, only_password: bool) -> Result<(), String> {
    done(call("Insert", &(window, text, only_password))?)
}

pub fn tab(window: &str) -> Result<(), String> {
    done(call("Tab", &(window,))?)
}

fn done(error: String) -> Result<(), String> {
    if error.is_empty() { Ok(()) } else { Err(error) }
}

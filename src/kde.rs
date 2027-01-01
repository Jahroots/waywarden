//! KDE Plasma 6: focused window told by KWin, typing through the RemoteDesktop portal.

use serde_json::Value;
use std::{
    collections::HashMap,
    fs,
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::PathBuf,
    pin::Pin,
    sync::mpsc,
    time::Duration,
};
use zbus::{
    Connection, Message, MessageStream, ObjectPath, OwnedObjectPath, OwnedVariant, Variant, block_on,
    export::futures_core::Stream, message::Type,
};

type Res<T> = Result<T, Box<dyn std::error::Error>>;
type Options<'a> = HashMap<&'a str, Variant<'a>>;

const KWIN: &str = "org.kde.KWin";
const PORTAL: &str = "org.freedesktop.portal.Desktop";
const DESKTOP: &str = "/org/freedesktop/portal/desktop";
const REMOTE: &str = "org.freedesktop.portal.RemoteDesktop";

pub fn running() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.split(':').any(|d| d == "KDE"))
}

async fn next(stream: &mut MessageStream) -> Res<Message> {
    let msg = std::future::poll_fn(|cx| Pin::new(&mut *stream).poll_next(cx)).await;
    Ok(msg.ok_or("D-Bus connection closed")??)
}

/// Unique name behind `name`, to recognise its messages: any program can send us some.
async fn owner(conn: &Connection, name: &str) -> zbus::Result<String> {
    let bus = "org.freedesktop.DBus";
    let reply = conn.call_method(Some(bus), "/org/freedesktop/DBus", Some(bus), "GetNameOwner", &name).await?;
    reply.body().deserialize()
}

/// JSON description of the focused window, `null` when there is none.
pub fn active_window() -> Result<Value, String> {
    // A thread, because KWin never answers if the script fails.
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || tx.send(block_on(ask_kwin()).map_err(|e| format!("KWin: {e}"))));
    rx.recv_timeout(Duration::from_secs(2)).map_err(|_| "KWin did not answer")?
}

/// KWin has no call for this: a script it runs sends the answer back to us.
async fn ask_kwin() -> Res<Value> {
    let conn = Connection::session().await?;
    let kwin = owner(&conn, KWIN).await?;
    let me = conn.unique_name().ok_or("no D-Bus name")?;
    let name = format!("waywarden{}", me.replace([':', '.'], "-"));
    let file = format!("{}/{name}.js", std::env::var("XDG_RUNTIME_DIR")?);
    fs::write(
        &file,
        format!(
            r#"const w = workspace.activeWindow;
callDBus("{me}", "/", "org.waywarden.Reply", "Window", JSON.stringify(
  w && {{id: String(w.internalId), pid: w.pid, app: String(w.resourceClass), title: w.captionNormal}}));"#
        ),
    )?;
    let answer = run_script(&conn, &kwin, &file, &name).await;
    let _ = conn.call_method(Some(KWIN), "/Scripting", Some("org.kde.kwin.Scripting"), "unloadScript", &name).await;
    let _ = fs::remove_file(file);
    answer
}

async fn run_script(conn: &Connection, kwin: &str, file: &str, name: &str) -> Res<Value> {
    let mut stream = MessageStream::from(conn);
    let scripting = Some("org.kde.kwin.Scripting");
    let reply = conn.call_method(Some(KWIN), "/Scripting", scripting, "loadScript", &(file, name)).await?;
    let id: i32 = reply.body().deserialize()?;
    let script = format!("/Scripting/Script{id}");
    conn.call_method(Some(KWIN), script, Some("org.kde.kwin.Script"), "run", &()).await?;
    loop {
        let msg = next(&mut stream).await?;
        let head = msg.header();
        if head.member().is_some_and(|m| m == "Window") && head.sender().is_some_and(|s| s.as_str() == kwin) {
            return Ok(serde_json::from_str(&msg.body().deserialize::<String>()?)?);
        }
    }
}

/// Virtual keyboard, released by the portal when this connection closes.
pub struct Keyboard {
    conn: Connection,
    session: OwnedObjectPath,
}

impl Keyboard {
    /// KDE asks the user the first time, then remembers the answer.
    /// The first keys get lost for a few milliseconds: wait at least 50 ms before typing.
    pub fn open() -> Result<Self, String> {
        block_on(Self::start()).map_err(|e| format!("KDE keyboard access: {e}"))
    }

    async fn start() -> Res<Self> {
        let conn = Connection::session().await?;
        // Wakes the portal up, so that it has an owner.
        let peer = Some("org.freedesktop.DBus.Peer");
        conn.call_method(Some(PORTAL), DESKTOP, peer, "Ping", &()).await?;

        let options = HashMap::from([("session_handle_token", "waywarden".into())]);
        let results = request(&conn, "CreateSession", None, options).await?;
        let handle = results.get("session_handle").ok_or("no session")?.try_clone()?;
        let session = OwnedObjectPath::try_from(String::try_from(handle)?)?;

        // Keyboard only, remembered until revoked.
        let mut options: Options = HashMap::from([("types", 1u32.into()), ("persist_mode", 2u32.into())]);
        let token = token_file().and_then(|f| fs::read_to_string(f).ok()).unwrap_or_default();
        if !token.is_empty() {
            options.insert("restore_token", token.as_str().into());
        }
        request(&conn, "SelectDevices", Some(&session), options).await?;
        let results = request(&conn, "Start", Some(&session), HashMap::new()).await?;
        // Each token works once: without the new one, KDE only asks again.
        if let Some(token) = results.get("restore_token")
            && let Err(e) = save_token(&String::try_from(token.try_clone()?)?)
        {
            eprintln!("waywarden: KDE will ask again, its answer could not be saved: {e}");
        }
        Ok(Self { conn, session })
    }

    pub fn type_text(&self, text: &str) -> Result<(), String> {
        for c in text.chars() {
            for state in [1u32, 0] {
                let args = (&self.session, Options::new(), keysym(c), state);
                block_on(self.conn.call_method(Some(PORTAL), DESKTOP, Some(REMOTE), "NotifyKeyboardKeysym", &args))
                    .map_err(|e| format!("KDE could not type the text: {e}"))?;
            }
        }
        Ok(())
    }
}

/// Calls a portal method, then waits for the `Response` signal of its request.
async fn request(
    conn: &Connection,
    method: &str,
    session: Option<&ObjectPath<'_>>,
    mut options: Options<'_>,
) -> Res<HashMap<String, OwnedVariant>> {
    let token = format!("waywarden_{method}");
    options.insert("handle_token", token.as_str().into());
    let me = conn.unique_name().ok_or("no D-Bus name")?.trim_start_matches(':').replace('.', "_");
    let path = format!("/org/freedesktop/portal/desktop/request/{me}/{token}");
    let portal = owner(conn, PORTAL).await?;
    let mut stream = MessageStream::from(conn);
    let (to, interface) = (Some(PORTAL), Some(REMOTE));
    match session {
        None => conn.call_method(to, DESKTOP, interface, method, &options).await?,
        // The empty string stands for our parent window: there is none.
        Some(s) if method == "Start" => conn.call_method(to, DESKTOP, interface, method, &(s, "", options)).await?,
        Some(s) => conn.call_method(to, DESKTOP, interface, method, &(s, options)).await?,
    };
    loop {
        let msg = next(&mut stream).await?;
        let head = msg.header();
        if msg.message_type() == Type::Signal
            && head.path().is_some_and(|p| p.as_str() == path)
            && head.sender().is_some_and(|s| s.as_str() == portal)
        {
            let (code, results): (u32, HashMap<String, OwnedVariant>) = msg.body().deserialize()?;
            return if code == 0 { Ok(results) } else { Err("refused".into()) };
        }
    }
}

/// X11 key symbol: Latin-1 as is, the rest of Unicode shifted.
fn keysym(c: char) -> i32 {
    match c as i32 {
        0x09 => 0xff09, // Tab
        cp @ (0x20..=0x7e | 0xa0..=0xff) => cp,
        cp => 0x0100_0000 | cp,
    }
}

fn token_file() -> Option<PathBuf> {
    let absolute = |var| std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute());
    let state = absolute("XDG_STATE_HOME").or_else(|| Some(absolute("HOME")?.join(".local/state")))?;
    Some(state.join("waywarden/kde-token"))
}

/// Whoever reads the token can type without KDE asking: for the user's eyes only.
fn save_token(token: &str) -> std::io::Result<()> {
    let file = token_file().ok_or(std::io::ErrorKind::NotFound)?;
    fs::DirBuilder::new().recursive(true).mode(0o700).create(file.parent().expect("has a parent"))?;
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true).mode(0o600).open(file)?.write_all(token.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keysyms() {
        for (c, expected) in [('a', 0x61), ('~', 0x7e), ('é', 0xe9), ('€', 0x0100_20ac), ('中', 0x0100_4e2d), ('\t', 0xff09)] {
            assert_eq!(keysym(c), expected, "{c}");
        }
    }
}

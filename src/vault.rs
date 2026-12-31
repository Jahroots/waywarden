//! Accès au coffre. Seul module qui connaît `rbw`.
//! Pas de `Debug` sur `Secret` : rien ne doit pouvoir l'écrire dans un log.

use serde_json::Value;
use std::process::{Command, Stdio};

pub struct Entry {
    pub id: String,
    pub name: String,
    pub user: String,
    pub uris: Vec<String>,
}

pub struct Secret {
    pub user: Option<String>,
    pub password: Option<String>,
    pub has_totp: bool,
    /// URI et mode de correspondance (voir `urls::matches`).
    pub uris: Vec<(String, u64)>,
}

fn rbw(args: &[&str]) -> Result<String, String> {
    let out = Command::new("rbw")
        .args(args)
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| format!("rbw ne se lance pas : {e}"))?;
    if !out.status.success() {
        return Err("rbw a échoué ou le déverrouillage a été annulé. Teste « rbw unlock » dans un terminal.".into());
    }
    String::from_utf8(out.stdout).map_err(|_| "réponse illisible de rbw".into())
}

fn json(args: &[&str]) -> Result<Value, String> {
    serde_json::from_str(&rbw(args)?).map_err(|_| "réponse inattendue de rbw".into())
}

fn text(v: &Value) -> Option<String> {
    v.as_str().filter(|s| !s.is_empty()).map(String::from)
}

/// Identifiants du coffre, sans secret. `rbw` demande le déverrouillage si besoin.
pub fn logins() -> Result<Vec<Entry>, String> {
    Ok(parse_logins(&json(&["list", "--raw"])?))
}

fn parse_logins(v: &Value) -> Vec<Entry> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter(|e| e["type"] == "Login")
        .filter_map(|e| {
            Some(Entry {
                id: text(&e["id"])?,
                name: text(&e["name"]).unwrap_or_default(),
                user: text(&e["user"]).unwrap_or_default(),
                uris: e["uris"].as_array().into_iter().flatten().filter_map(text).collect(),
            })
        })
        .collect()
}

pub fn secret(id: &str) -> Result<Secret, String> {
    Ok(parse_secret(&json(&["get", "--raw", id])?))
}

fn parse_secret(v: &Value) -> Secret {
    let d = &v["data"];
    Secret {
        user: text(&d["username"]),
        password: text(&d["password"]),
        has_totp: text(&d["totp"]).is_some(),
        uris: d["uris"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|u| Some((text(&u["uri"])?, u["match_type"].as_u64().unwrap_or(0))))
            .collect(),
    }
}

pub fn totp(id: &str) -> Result<String, String> {
    Ok(rbw(&["code", id])?.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_rbw_json() {
        let list = parse_logins(&json!([
            {"id": "1", "name": "Site", "user": null, "folder": null, "uris": ["https://a.fr"], "type": "Login"},
            {"id": "2", "name": "Note", "user": null, "folder": null, "uris": null, "type": "Note"}
        ]));
        assert_eq!(list.len(), 1);
        assert_eq!((list[0].user.as_str(), list[0].uris.len()), ("", 1));

        let s = parse_secret(&json!({"id": "1", "data": {"username": "u", "password": "p", "totp": null,
            "uris": [{"uri": "https://a.fr", "match_type": null}, {"uri": "https://b.fr", "match_type": 5}]}}));
        assert!(!s.has_totp);
        assert_eq!(s.uris, [("https://a.fr".to_string(), 0), ("https://b.fr".to_string(), 5)]);
    }
}

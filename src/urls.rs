//! Correspondance entre l'URL de la page et les URI du coffre.
//! En cas de doute, on ne propose rien : la recherche manuelle reste possible.

#[derive(Debug, PartialEq, Clone)]
pub struct Origin {
    pub scheme: String,
    /// Hôte en minuscules, avec le port s'il n'est pas celui du protocole.
    pub host: String,
}

/// Origine d'une URL http(s). Une URI sans protocole est traitée comme du https.
pub fn origin(url: &str) -> Option<Origin> {
    let url = url.trim();
    let (scheme, rest) = url.split_once("://").unwrap_or(("https", url));
    let scheme = scheme.to_ascii_lowercase();
    let default_port = match scheme.as_str() {
        "https" => ":443",
        "http" => ":80",
        _ => return None,
    };
    let authority = rest.split(['/', '?', '#', '\\']).next()?;
    // Dans https://banque.fr@pirate.com, l'hôte réel est pirate.com.
    let host = authority.rsplit('@').next()?.to_ascii_lowercase();
    let host = host.strip_suffix(default_port).unwrap_or(&host);
    if host.is_empty() || host.contains(char::is_whitespace) {
        return None;
    }
    Some(Origin { scheme, host: host.to_string() })
}

/// Même hôte, ou page sur un sous-domaine de l'hôte enregistré.
// ponytail: suffixe strict au lieu du domaine de base (Public Suffix List). Une entrée
// « accounts.x.com » n'est pas proposée sur « mail.x.com » ; crate `psl` si ça gêne.
fn same_domain(saved: &Origin, page: &Origin) -> bool {
    let base = saved.host.strip_prefix("www.").unwrap_or(&saved.host);
    saved.scheme == page.scheme && (page.host == base || page.host.ends_with(&format!(".{base}")))
}

/// Filtre large, sans tenir compte du mode de correspondance.
pub fn may_match(saved: &str, page: &str) -> bool {
    matches!((origin(saved), origin(page)), (Some(s), Some(p)) if same_domain(&s, &p))
}

/// Règles de Bitwarden : 0 domaine (défaut), 1 hôte, 2 commence par, 3 exact, 4 regex, 5 jamais.
// ponytail: les regex ne sont jamais proposées ; crate `regex` si le coffre en contient.
pub fn matches(saved: &str, mode: u64, page: &str) -> bool {
    if !may_match(saved, page) {
        return false;
    }
    let same_host = origin(saved) == origin(page);
    match mode {
        0 => true,
        1 => same_host,
        2 => same_host && page.starts_with(saved),
        3 => page.trim_end_matches('/') == saved.trim_end_matches('/'),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn domain() {
        for page in ["https://example.com/login", "https://app.example.com", "https://EXAMPLE.com:443/"] {
            assert!(matches("https://www.example.com/x", 0, page), "{page}");
            assert!(matches("example.com", 0, page), "{page}");
        }
    }

    #[test]
    fn phishing() {
        for page in [
            "https://example.com.evil.net/",
            "https://evilexample.com/",
            "https://example.com@evil.net/",
            "https://evil.net/https://example.com",
            "https://evil.net\\@example.com/",
            "https://evil.net/?u=.example.com",
            "https://evil.net#.example.com",
            "http://example.com/",
            "https://example.com:8443/",
            "file:///example.com",
            "about:blank",
            "",
        ] {
            for mode in 0..=5 {
                assert!(!matches("https://example.com", mode, page), "{page} mode {mode}");
            }
        }
    }

    #[test]
    fn modes() {
        let page = "https://app.example.com/login/step";
        assert!(!matches("https://example.com", 1, page));
        assert!(matches("https://app.example.com", 1, page));
        assert!(matches("https://app.example.com/login", 2, page));
        assert!(!matches("https://app.example.com/admin", 2, page));
        assert!(matches(page, 3, page));
        assert!(!matches("https://app.example.com/login", 3, page));
        assert!(!matches("https://app.example.com", 4, page));
        assert!(!matches("https://app.example.com", 5, page));
    }

    #[test]
    fn degenerate_vault_uris() {
        for saved in ["", "www.", "https://", ".", "androidapp://com.example", "com"] {
            assert!(!matches(saved, 0, "https://example.org/"), "{saved:?}");
        }
    }
}

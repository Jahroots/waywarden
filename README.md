# waywarden

Remplit tes identifiants Bitwarden sous [Sway](https://swaywm.org), dans les navigateurs, les applications et les terminaux, avec un seul raccourci et sans extension de navigateur.

> Projet personnel, non affilié à Bitwarden, Inc. Seul Sway est pris en charge pour l'instant.

![Démo : le menu propose les comptes du site, remplit les champs, puis alerte sur une adresse inconnue](docs/demo.gif)

*Démo enregistrée avec un faux coffre et des identifiants fictifs.*

## Fonctionnement

1. Clique dans le champ à remplir, puis appuie sur le raccourci.
2. `waywarden` demande à Sway quelle fenêtre est active. Dans un navigateur, il lit l'adresse de la page par l'accessibilité de Linux (AT-SPI).
3. Le menu propose les comptes enregistrés pour ce site.
4. Il vérifie que la fenêtre et le site n'ont pas changé, puis tape les identifiants. **Il n'appuie jamais sur Entrée** : c'est toi qui valides.

| Touche dans le menu | Saisie |
|---|---|
| Entrée | Identifiant, Tab, mot de passe |
| Alt+i | Identifiant seul |
| Alt+m | Mot de passe seul |
| Alt+c | Code 2FA (TOTP) |
| Échap | Rien |

- **Adresse absente du coffre** : le menu affiche une alerte, car il peut s'agir d'hameçonnage. La recherche dans tout le coffre reste possible.
- **Adresse illisible, ou application de bureau** : le menu affiche « Adresse non vérifiée » et tous les comptes. À toi de vérifier où tu te trouves.
- **Terminal** : seul le mot de passe peut être saisi. Vérifie d'abord que l'invite masque la saisie.

## Navigateurs

| Navigateur | Lecture de l'adresse | Réglage nécessaire |
|---|---|---|
| Firefox | ✅ | accessibilité |
| Zen | ✅ | accessibilité |
| Brave | ✅ | accessibilité et option de lancement |
| Chromium | ✅ | accessibilité et option de lancement |
| Chrome (Flatpak) | ✅ | accessibilité et option de lancement |
| Sanderling | ❌ recherche manuelle | n'expose rien à l'accessibilité |

Les autres navigateurs n'ont pas été testés. Si l'adresse est illisible, `waywarden` passe en recherche manuelle.

## Dépendances

| Programme | Rôle | Version testée |
|---|---|---|
| [Sway](https://swaywm.org) | fenêtre active | 1.12 |
| [rbw](https://github.com/doy/rbw) | accès au coffre (client Bitwarden non officiel) | 1.15.0 |
| [fuzzel](https://codeberg.org/dnkl/fuzzel) | menu | 1.15.1 |
| [wtype](https://github.com/atx/wtype) | saisie au clavier | 0.4 |
| at-spi2-core | accessibilité | 2.62 |
| libnotify | messages d'erreur | 0.8 |

Sous Arch et CachyOS :

```sh
sudo pacman -S sway rbw fuzzel wtype at-spi2-core libnotify rustup
```

La compilation demande Rust 1.89 ou plus récent. Les seules dépendances Rust directes sont `zbus` et `serde_json`.

## Installation

```sh
cargo build --release
install -Dm755 target/release/waywarden ~/.local/bin/waywarden
```

### 1. Connecter le coffre

```sh
rbw config set email toi@example.com
rbw register   # seulement si le serveur Bitwarden le demande
rbw login
```

`rbw` accepte la double authentification par e-mail, application ou YubiKey OTP, mais ni passkey (WebAuthn) ni Duo.

### 2. Configurer Sway

```
bindsym $mod+Shift+p exec ~/.local/bin/waywarden
exec busctl --user set-property org.a11y.Bus /org/a11y/bus org.a11y.Status IsEnabled b true
```

La seconde ligne active l'accessibilité à chaque session. Redémarre ensuite les navigateurs ouverts.

### 3. Navigateurs basés sur Chromium

Ajoute cette option dans `~/.config/brave-flags.conf` ou `~/.config/chromium-flags.conf` :

```
--force-renderer-accessibility
```

Chrome en Flatpak ne lit pas ces fichiers : passe l'option à son lancement.

### 4. Verrouiller le coffre avec l'écran (conseillé)

Par défaut, `rbw` reverrouille le coffre au bout d'une heure. Pour le faire aussi avec l'écran, utilise un script comme commande de verrouillage :

```sh
#!/bin/sh
# Un échec de rbw ne doit jamais empêcher le verrouillage de l'écran.
timeout 2 rbw lock
exec swaylock
```

## Sécurité et limites

- Les mots de passe passent à `wtype` par l'entrée standard : jamais en argument, dans le presse-papiers ou sur le disque.
- **Le champ n'est pas vérifié.** `waywarden` contrôle le site et refuse la barre d'adresse, mais pas quel champ de la page a le curseur. Un mot de passe peut donc finir dans un champ visible, ou dans une iframe.
- **L'accessibilité a un coût** : tout programme de ta session peut lire le contenu des pages ouvertes, et les navigateurs peuvent ralentir.
- **`rbw` est un outil tiers** qui reçoit ton mot de passe maître.
- **La correspondance est plus stricte que celle de Bitwarden** : une entrée `accounts.example.com` n'est pas proposée sur `mail.example.com`, une entrée en `https` n'est jamais proposée en `http`, et les règles par expression régulière sont ignorées.
- Si deux pages web sont visibles côte à côte dans la même fenêtre, `waywarden` passe en recherche manuelle.

## Dépannage

| Message | Que faire |
|---|---|
| « Adresse non vérifiée » dans un navigateur pris en charge | Active l'accessibilité, vérifie l'option de lancement, puis redémarre le navigateur |
| « Aucun identifiant » sur un site connu | Compare le domaine affiché à celui enregistré dans Bitwarden |
| « le curseur est dans la barre du navigateur » | Clique dans le champ à remplir, puis relance |
| « rbw a échoué » | Lance `rbw unlock` dans un terminal |

## Développement

```sh
cargo test          # tests automatiques, sans navigateur ni coffre
tests/e2e.sh        # vrais navigateurs, rbw simulé ; ne touche ni au clavier ni à la souris
docs/demo.sh        # régénère la démo dans un Sway sans écran, isolé de ta session
```

| Fichier | Rôle |
|---|---|
| `src/main.rs` | déroulement, menu et saisie |
| `src/window.rs` | fenêtre active et adresse de la page |
| `src/urls.rs` | correspondance entre l'adresse et le coffre |
| `src/vault.rs` | accès à `rbw` |

## Licence

[MIT](LICENSE)

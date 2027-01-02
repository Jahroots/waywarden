# waywarden

*[English](README.md)*

Remplit tes identifiants Bitwarden sous Wayland (Sway, Hyprland, niri, KDE Plasma, GNOME) : dans les navigateurs, les applications et les terminaux, avec un seul raccourci et sans extension de navigateur. Sous [macOS](#macos), dans les navigateurs seulement.

> Projet personnel, non affilié à Bitwarden, Inc.

![Démo : le menu propose les comptes du site, remplit les champs, puis alerte sur une adresse inconnue](docs/demo.gif)

*Démo enregistrée avec un faux coffre et des identifiants fictifs. L'application affiche ses messages en anglais.*

## Fonctionnement

1. Clique dans le champ à remplir, puis appuie sur le raccourci.
2. waywarden demande au compositeur quelle fenêtre est active. Dans un navigateur, il lit l'adresse de la page par l'accessibilité de Linux (AT-SPI).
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
- **Adresse illisible, ou application de bureau** : le menu affiche « Address not verified » et tous les comptes. À toi de vérifier où tu te trouves.
- **Terminal** : seul le mot de passe peut être saisi. Vérifie d'abord que l'invite masque la saisie.

## Environnements pris en charge

| Compositeur | État |
|---|---|
| Sway | ✅ testé |
| Hyprland | 🧪 expérimental, pas encore testé dans une vraie session |
| niri | 🧪 expérimental, pas encore testé dans une vraie session |
| KDE Plasma 6 (Wayland) | 🧪 expérimental, testé seulement dans un conteneur |
| GNOME 49 à 51 (Wayland) | 🧪 expérimental, 51 testé dans un conteneur, 49 et 50 pas testés ; demande [notre extension](#2-ajouter-un-raccourci) |

| Navigateur | Lecture de l'adresse | Réglage nécessaire |
|---|---|---|
| Firefox | ✅ | accessibilité |
| Zen | ✅ | accessibilité |
| Brave | ✅ | accessibilité et option de lancement |
| Chromium | ✅ | accessibilité et option de lancement |
| Chrome (Flatpak) | ✅ | accessibilité et option de lancement |
| Sanderling 0.1.0-preview.29 ou plus récent | ✅ | accessibilité |

Les autres navigateurs n'ont pas été testés. Si l'adresse est illisible, waywarden passe en recherche manuelle.

| macOS | État |
|---|---|
| Sonoma 14 (Intel), avec Safari, Chrome et Firefox | 🧪 expérimental : testé sur un seul Mac. Voir [macOS](#macos) |

## Dépendances

| Programme | Rôle | Version testée |
|---|---|---|
| [rbw](https://github.com/doy/rbw) | accès au coffre (client Bitwarden non officiel) | 1.15.0 |
| [fuzzel](https://codeberg.org/dnkl/fuzzel) ou [rofi](https://github.com/davatorium/rofi) | menu | 1.15.1 / 2.1.2 |
| [wtype](https://github.com/atx/wtype) | saisie au clavier (pas utilisé sous KDE et GNOME) | 0.4 |
| at-spi2-core | accessibilité | 2.62 |
| libnotify | messages d'erreur | 0.8 |

Le paquet AUR les installe tous, sauf le menu. Pour compiler depuis les sources sous Arch et CachyOS :

```sh
sudo pacman -S rbw fuzzel wtype at-spi2-core libnotify rustup
```

`fuzzel` est utilisé s'il est installé, sinon `rofi`. `WAYWARDEN_MENU=rofi` ou `WAYWARDEN_MENU=fuzzel` impose le choix. GNOME demande rofi 2, avec la prise en charge de X11 : fuzzel n'y marche pas.

La compilation demande Rust 1.89 ou plus récent. Les seules dépendances Rust directes sont `serde_json` et, sous Linux, `zbus`.

## Installation

Sur Arch et ses dérivées, depuis l'[AUR](https://aur.archlinux.org/packages/waywarden), avec fuzzel ou rofi comme menu :

```sh
paru -S waywarden fuzzel
```

Depuis les sources :

```sh
cargo build --release
install -Dm755 target/release/waywarden ~/.local/bin/waywarden
install -Dm644 assets/waywarden.desktop ~/.local/share/applications/waywarden.desktop
```

### 1. Connecter le coffre

```sh
rbw config set email toi@example.com
rbw register   # seulement si le serveur Bitwarden le demande
rbw login
```

`rbw` accepte la double authentification par e-mail, application ou YubiKey OTP, mais ni passkey (WebAuthn) ni Duo.

### 2. Ajouter un raccourci

Chaque exemple active aussi l'accessibilité à l'ouverture de session. Si tu as installé depuis les sources, écris `~/.local/bin/waywarden` au lieu de `waywarden` (avec `spawn-sh` au lieu de `spawn` dans niri). Redémarre ensuite les navigateurs ouverts.

**Sway**

```
bindsym $mod+Shift+p exec waywarden
exec busctl --user set-property org.a11y.Bus /org/a11y/bus org.a11y.Status IsEnabled b true
```

**Hyprland** (`hyprland.lua`)

```lua
hl.bind("SUPER + SHIFT + P", hl.dsp.exec_cmd("waywarden"))
hl.on("hyprland.start", function ()
  hl.exec_cmd("busctl --user set-property org.a11y.Bus /org/a11y/bus org.a11y.Status IsEnabled b true")
end)
```

**niri** (`Mod+Shift+P` éteint les écrans dans la configuration par défaut, d'où une autre touche ; ajoute le raccourci à ta section `binds` existante)

```kdl
spawn-at-startup "busctl" "--user" "set-property" "org.a11y.Bus" "/org/a11y/bus" "org.a11y.Status" "IsEnabled" "b" "true"

binds {
    Mod+Alt+P { spawn "waywarden"; }
}
```

**KDE Plasma**

Dans Configuration du système → Clavier → Raccourcis, ajoute une application, choisis Waywarden, puis définis son raccourci. Pour activer l'accessibilité à l'ouverture de session, crée `~/.config/autostart/accessibility.desktop` :

```ini
[Desktop Entry]
Type=Application
Name=Enable accessibility
Exec=busctl --user set-property org.a11y.Bus /org/a11y/bus org.a11y.Status IsEnabled b true
```

La première fois, KDE demande si waywarden peut contrôler le clavier. Il retient ta réponse, mais affiche une notification à chaque saisie.

**GNOME**

GNOME n'indique pas aux autres programmes quelle fenêtre est active, et les touches simulées donnent de mauvais caractères avec certains claviers (`$`, `<` et `>` sur un clavier français). waywarden est donc fourni avec une petite extension GNOME. Le paquet AUR l'installe. Sinon, depuis le dossier des sources :

```sh
id=waywarden@jahroots.github.io
mkdir -p ~/.local/share/gnome-shell/extensions
cp -rT assets/gnome-extension ~/.local/share/gnome-shell/extensions/$id
```

Ferme puis rouvre ta session, puis active l'extension et l'accessibilité :

```sh
gnome-extensions enable waywarden@jahroots.github.io
gsettings set org.gnome.desktop.interface toolkit-accessibility true
```

Ajoute ensuite le raccourci dans Paramètres → Clavier → Voir et personnaliser les raccourcis → Raccourcis personnalisés, avec la commande `waywarden`.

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

## Lancement depuis un lanceur

Le fichier `.desktop` fait apparaître waywarden comme une application dans les lanceurs tels que rofi, walker, vicinae ou [look](https://github.com/kunkka19xx/look). waywarden attend que le lanceur se ferme, puis vise la fenêtre du dessous. Le lanceur ne voit jamais tes identifiants : il ne peut donc ni les indexer, ni les mettre en cache.

Si le lanceur ne trouve pas `waywarden`, `~/.local/bin` manque sans doute au `PATH` de ta session : mets le chemin complet dans la ligne `Exec` du fichier.

## macOS

Expérimental, et seulement pour les pages web : les applications et les terminaux sont refusés. Les sections précédentes concernent Linux. Sous macOS, waywarden a son propre menu et n'a besoin ni de fuzzel ni de wtype.

Sur Apple Silicon avec macOS 15 ou plus récent, avec [Homebrew](https://brew.sh), qui compile waywarden et installe aussi `rbw` et `pinentry-mac` :

```sh
brew install jahroots/tap/waywarden
rbw config set pinentry pinentry-mac   # demande le mot de passe maître dans une fenêtre
rbw config set email toi@example.com
rbw register   # seulement si le serveur Bitwarden le demande
rbw login
waywarden start
```

Sur un Mac Intel ou un macOS plus ancien, remplace la première commande : installe Rust 1.89 ou plus récent avec [rustup](https://rustup.rs), lance `brew install rbw pinentry-mac`, puis `cargo install --locked --path .` depuis le dossier des sources.

macOS demande l'autorisation Accessibilité : active waywarden dans Réglages Système → Confidentialité et sécurité → Accessibilité. Clique ensuite dans un champ d'une page web et appuie sur **Control+Option+P**. Dans le menu, Option remplace Alt : Option+i, Option+m et Option+c.

`waywarden start` le lance aussi à chaque ouverture de session. `waywarden stop` annule tout cela : lance-le avant de désinstaller waywarden. Relance `start` après une mise à jour ou un changement de ton `PATH`.

- **Après une mise à jour**, macOS peut refuser waywarden alors qu'il paraît toujours autorisé, car le programme n'est pas signé par un compte développeur Apple. Retire waywarden de la liste Accessibilité, puis relance `waywarden start`.
- **L'autorisation est large** : elle permet à waywarden de lire les fenêtres et de taper dans toutes tes applications. Il ne s'en sert que quand tu appuies sur le raccourci.
- **Les mots de passe ne vont que dans les champs de mot de passe**, tels que le navigateur les décrit. Si une page affiche le mot de passe en clair, masque-le d'abord.
- **L'adresse est celle du cadre où se trouve le curseur**, et non celle de la page entière quand elles diffèrent.

## Sécurité et limites

- Les mots de passe passent à `wtype` par l'entrée standard : jamais en argument, dans le presse-papiers ou sur le disque.
- **Sous KDE**, le texte passe par le portail du bureau au lieu de `wtype`. L'autorisation est gardée dans `~/.local/state/waywarden/kde-token`, lisible par toi seul. Un programme lancé sous ton compte pourrait quand même la lire, puis taper sans que KDE te demande ton accord. Supprime ce fichier pour que KDE repose la question.
- **Sous GNOME**, l'extension insère le texte, et seulement dans la fenêtre indiquée par waywarden. D'autres programmes de ta session peuvent aussi l'appeler, mais GNOME les laisse déjà simuler un clavier sans rien demander. Les applications qui n'acceptent pas de texte venant de GNOME, comme d'anciennes applications X11, sont refusées.
- **Le champ n'est pas vérifié**, sauf sous macOS, et sous GNOME, où le mot de passe est retenu si Tab n'a pas mené à un champ mot de passe. waywarden contrôle le site et refuse la barre d'adresse, mais pas quel champ de la page a le curseur. Un mot de passe peut donc finir dans un champ visible, ou dans une iframe.
- **L'accessibilité a un coût** : tout programme de ta session peut lire le contenu des pages ouvertes, et les navigateurs peuvent ralentir.
- **`rbw` est un outil tiers** qui reçoit ton mot de passe maître.
- **La correspondance est plus stricte que celle de Bitwarden** : une entrée `accounts.example.com` n'est pas proposée sur `mail.example.com`, une entrée en `https` n'est jamais proposée en `http`, et les règles par expression régulière sont ignorées.
- Si deux pages web sont visibles côte à côte dans la même fenêtre, waywarden passe en recherche manuelle.

## Dépannage

| Message | Que faire |
|---|---|
| « Address not verified » dans un navigateur pris en charge | Active l'accessibilité, vérifie l'option de lancement, puis redémarre le navigateur |
| « No login for » sur un site connu | Compare le domaine affiché à celui enregistré dans Bitwarden |
| « the cursor is in the browser toolbar » | Clique dans le champ à remplir, puis relance |
| « KDE keyboard access: refused » | Recommence et accepte la demande de KDE |
| « turn on the Waywarden extension in GNOME » | Installe et active l'extension, puis ferme et rouvre ta session |
| « this is not a password field » (macOS) | Clique dans le champ du mot de passe, puis utilise Option+m |
| « not allowed by macOS » | Voir [macOS](#macos) |
| « rbw failed » | Lance `rbw unlock` dans un terminal |

## Développement

```sh
cargo test          # tests automatiques, sans navigateur ni coffre
tests/headless.sh tests/e2e.sh firefox zen brave chromium sanderling   # vrais navigateurs dans un Sway isolé et sans écran
tests/kde/run.sh firefox    # pareil sous KDE Plasma, dans un conteneur podman (aussi : chromium)
tests/gnome/run.sh firefox  # pareil sous GNOME
tests/macos.sh      # sur un Mac : waywarden avec un faux coffre et une page de connexion locale
docs/demo.sh        # régénère la démo dans un Sway sans écran, isolé de ta session
```

| Fichier | Rôle |
|---|---|
| `src/main.rs` | déroulement, commun à tous les systèmes |
| `src/linux.rs` | menu et saisie sous Linux |
| `src/window.rs` | fenêtre active et adresse de la page sous Linux |
| `src/kde.rs` | fenêtre active et saisie sous KDE |
| `src/gnome.rs`, `assets/gnome-extension` | la même chose sous GNOME |
| `src/macos` | tout ce qu'il faut pour macOS, par les interfaces C et Objective-C d'Apple |
| `src/urls.rs` | correspondance entre l'adresse et le coffre |
| `src/vault.rs` | accès à `rbw` |

Pour publier une version, mets à jour `Cargo.toml` et `Cargo.lock`, fusionne, puis pousse un tag signé. Une GitHub Action lance les tests et publie la version avec l'archive des sources que le paquet AUR télécharge :

```sh
git tag -s v0.3.0 -m "waywarden 0.3.0"
git push origin v0.3.0
```

## Licence

[MIT](LICENSE)

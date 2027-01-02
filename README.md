# waywarden

*[Français](README.fr.md)*

Fills your Bitwarden logins on Wayland (Sway, Hyprland, niri, KDE Plasma, GNOME): in browsers, desktop apps and terminals, with one shortcut and no browser extension. On [macOS](#macos), in browsers only.

> Personal project, not affiliated with Bitwarden, Inc.

![Demo: the menu offers the logins for the site, fills the form, then warns about an unknown address](docs/demo.gif)

*Recorded with a simulated vault and made-up credentials.*

## How it works

1. Click the field to fill, then press the shortcut.
2. waywarden asks the compositor which window is focused. In a browser, it reads the page address through Linux accessibility (AT-SPI).
3. The menu offers the logins saved for that site.
4. It checks that the window and site have not changed, then types the login. **It never presses Enter**: submitting is up to you.

| Key in the menu | Types |
|---|---|
| Enter | Username, Tab, password |
| Alt+i | Username only |
| Alt+m | Password only |
| Alt+c | 2FA code (TOTP) |
| Escape | Nothing |

- **Address not in your vault**: the menu shows a warning, since it may be a phishing site. You can still search the whole vault.
- **Unreadable address, or desktop app**: the menu shows "Address not verified" and every login. Check for yourself where you are.
- **Terminal**: only the password can be typed. Make sure the prompt hides it first.

## Supported environments

| Compositor | Status |
|---|---|
| Sway | ✅ tested |
| Hyprland | 🧪 experimental, not tested in a real session yet |
| niri | 🧪 experimental, not tested in a real session yet |
| KDE Plasma 6 (Wayland) | 🧪 experimental, tested in a container only |
| GNOME 49 to 51 (Wayland) | 🧪 experimental, 51 tested in a container, 49 and 50 not tested; needs [our extension](#2-add-a-shortcut) |

| Browser | Reads the address | Needs |
|---|---|---|
| Firefox | ✅ | accessibility |
| Zen | ✅ | accessibility |
| Brave | ✅ | accessibility and a launch flag |
| Chromium | ✅ | accessibility and a launch flag |
| Chrome (Flatpak) | ✅ | accessibility and a launch flag |
| Sanderling 0.1.0-preview.29 or later | ✅ | accessibility |

Other browsers have not been tested. When the address cannot be read, waywarden falls back to searching by hand.

| macOS | Status |
|---|---|
| Sonoma 14 (Intel), with Safari, Chrome and Firefox | 🧪 experimental: tested on one Mac only. See [macOS](#macos) |

## Requirements

| Program | Used for | Tested version |
|---|---|---|
| [rbw](https://github.com/doy/rbw) | vault access (unofficial Bitwarden client) | 1.15.0 |
| [fuzzel](https://codeberg.org/dnkl/fuzzel) or [rofi](https://github.com/davatorium/rofi) | menu | 1.15.1 / 2.1.2 |
| [wtype](https://github.com/atx/wtype) | typing (not used on KDE and GNOME) | 0.4 |
| at-spi2-core | accessibility | 2.62 |
| libnotify | error messages | 0.8 |

The AUR package installs all of them except the menu. To build from source on Arch-based distributions:

```sh
sudo pacman -S rbw fuzzel wtype at-spi2-core libnotify rustup
```

fuzzel is used when installed, rofi otherwise. GNOME needs rofi 2, with X11 support: fuzzel does not work there. Set `WAYWARDEN_MENU=rofi` or `WAYWARDEN_MENU=fuzzel` to choose.

Building needs Rust 1.89 or later. The only direct Rust dependencies are `serde_json` and, on Linux, `zbus`.

## Installation

On Arch-based distributions, from the [AUR](https://aur.archlinux.org/packages/waywarden), with fuzzel or rofi as the menu:

```sh
paru -S waywarden fuzzel
```

From source:

```sh
cargo build --release
install -Dm755 target/release/waywarden ~/.local/bin/waywarden
install -Dm644 assets/waywarden.desktop ~/.local/share/applications/waywarden.desktop
```

### 1. Connect your vault

```sh
rbw config set email you@example.com
rbw register   # only if the Bitwarden server asks for it
rbw login
```

`rbw` supports two-step login by email, authenticator app or YubiKey OTP, but not passkeys (WebAuthn) or Duo.

### 2. Add a shortcut

Each example also enables accessibility at login. If you installed from source, write `~/.local/bin/waywarden` instead of `waywarden` (with `spawn-sh` instead of `spawn` in niri). Restart any open browser afterwards.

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

**niri** (`Mod+Shift+P` turns the monitors off in the default config, hence another key; add the bind to your existing `binds` section)

```kdl
spawn-at-startup "busctl" "--user" "set-property" "org.a11y.Bus" "/org/a11y/bus" "org.a11y.Status" "IsEnabled" "b" "true"

binds {
    Mod+Alt+P { spawn "waywarden"; }
}
```

**KDE Plasma**

In System Settings → Keyboard → Shortcuts, add an application, choose Waywarden, then set its shortcut. To enable accessibility at login, create `~/.config/autostart/accessibility.desktop`:

```ini
[Desktop Entry]
Type=Application
Name=Enable accessibility
Exec=busctl --user set-property org.a11y.Bus /org/a11y/bus org.a11y.Status IsEnabled b true
```

The first time, KDE asks whether waywarden may control the keyboard. It remembers your answer, but shows a notification each time waywarden types.

**GNOME**

GNOME does not tell other programs which window is focused, and simulated keys give wrong characters in some layouts (`$`, `<` and `>` on a French keyboard). waywarden therefore comes with a small GNOME extension. The AUR package installs it. Otherwise, from the source folder:

```sh
id=waywarden@jahroots.github.io
mkdir -p ~/.local/share/gnome-shell/extensions
cp -rT assets/gnome-extension ~/.local/share/gnome-shell/extensions/$id
```

Log out and in again, then turn it on, along with accessibility:

```sh
gnome-extensions enable waywarden@jahroots.github.io
gsettings set org.gnome.desktop.interface toolkit-accessibility true
```

Then add the shortcut in Settings → Keyboard → View and Customize Shortcuts → Custom Shortcuts, with the command `waywarden`.

### 3. Chromium-based browsers

Add this flag to `~/.config/brave-flags.conf` or `~/.config/chromium-flags.conf`:

```
--force-renderer-accessibility
```

Chrome from Flatpak does not read these files: pass the flag when launching it.

### 4. Lock the vault with the screen (recommended)

By default, `rbw` locks the vault again after an hour. To also lock it with the screen, use a script as your lock command:

```sh
#!/bin/sh
# A failure in rbw must never prevent the screen from locking.
timeout 2 rbw lock
exec swaylock
```

## Starting it from a launcher

The `.desktop` file makes waywarden show up as an app in launchers such as rofi, walker, vicinae or [look](https://github.com/kunkka19xx/look). It waits for the launcher to close, then targets the window underneath. The launcher never sees your logins, so it cannot index or cache them.

If the launcher does not find `waywarden`, `~/.local/bin` is probably missing from your session's `PATH`: put the full path in the file's `Exec` line.

## macOS

Experimental, and for web pages only: desktop apps and terminals are refused. The sections above are about Linux. On macOS, waywarden has its own menu and needs neither fuzzel nor wtype.

On Apple silicon with macOS 15 or later, with [Homebrew](https://brew.sh), which builds waywarden and installs `rbw` and `pinentry-mac` with it:

```sh
brew install jahroots/tap/waywarden
rbw config set pinentry pinentry-mac   # asks for the master password in a window
rbw config set email you@example.com
rbw register   # only if the Bitwarden server asks for it
rbw login
waywarden start
```

On an Intel Mac or an older macOS, replace the first command: install Rust 1.89 or later with [rustup](https://rustup.rs), run `brew install rbw pinentry-mac`, then `cargo install --locked --path .` from the source folder.

macOS asks for the Accessibility permission: turn on waywarden in System Settings → Privacy & Security → Accessibility. Then click a field in a web page and press **Control+Option+P**. In the menu, Option replaces Alt: Option+i, Option+m and Option+c.

`waywarden start` also starts it each time you log in. `waywarden stop` undoes this: run it before you uninstall waywarden. Run `start` again after an update or a change to your `PATH`.

- **After an update**, macOS can refuse waywarden although it still looks allowed, because the program is not signed by an Apple developer account. Remove waywarden from the Accessibility list, then run `waywarden start` again.
- **The permission is broad**: it lets waywarden read windows and type in all your apps. waywarden only uses it when you press the shortcut.
- **Passwords only go into password fields**, as the browser describes them. When a page shows the password in clear, hide it first.
- **The address is that of the frame with the cursor**, not of the whole page when they differ.

## Security and limits

- Passwords reach `wtype` through standard input: never as an argument, in the clipboard or on disk.
- **On KDE**, text goes through the desktop portal instead of `wtype`. The permission is kept in `~/.local/state/waywarden/kde-token`, readable by you only. A program running under your account could still read it, then type without KDE asking. Delete this file to make KDE ask again.
- **On GNOME**, the extension inserts the text, only into the window waywarden names. Other programs in your session can call it too, but GNOME already lets them simulate a keyboard without asking. Apps that do not take text from GNOME, such as older X11 ones, are refused.
- **The field is not checked**, except on macOS, and on GNOME, where the password is kept back if Tab did not lead to a password field. waywarden verifies the site and refuses the address bar, but not which field of the page has the cursor. A password can end up in a visible field, or in an iframe.
- **Accessibility has a cost**: any program in your session can read the pages you have open, and browsers may slow down.
- **`rbw` is a third-party tool** that receives your master password.
- **Matching is stricter than Bitwarden's**: a login for `accounts.example.com` is not offered on `mail.example.com`, an `https` login is never offered on `http`, and regular expression rules are ignored.
- When two web pages are visible side by side in one window, waywarden falls back to searching by hand.

## Troubleshooting

| Message | What to do |
|---|---|
| "Address not verified" in a supported browser | Enable accessibility, check the launch flag, then restart the browser |
| "No login for" a site you know | Compare the domain shown with the one saved in Bitwarden |
| "the cursor is in the browser toolbar" | Click the field to fill, then try again |
| "KDE keyboard access: refused" | Try again and accept KDE's request |
| "turn on the Waywarden extension in GNOME" | Install and turn on the extension, then log out and in again |
| "this is not a password field" (macOS) | Click the password field, then use Option+m |
| "not allowed by macOS" | See [macOS](#macos) |
| "rbw failed" | Run `rbw unlock` in a terminal |

## Development

```sh
cargo test          # automated tests, no browser or vault needed
tests/headless.sh tests/e2e.sh firefox zen brave chromium sanderling   # real browsers in an isolated, headless Sway
tests/kde/run.sh firefox    # same on KDE Plasma, in a podman container (also: chromium)
tests/gnome/run.sh firefox  # same on GNOME
tests/macos.sh      # on a Mac: waywarden with a made-up vault and a local login page
docs/demo.sh        # records the demo again in a headless Sway, isolated from your session
```

| File | Role |
|---|---|
| `src/main.rs` | flow, the same everywhere |
| `src/linux.rs` | menu and typing on Linux |
| `src/window.rs` | focused window and page address on Linux |
| `src/kde.rs` | focused window and typing on KDE |
| `src/gnome.rs`, `assets/gnome-extension` | the same on GNOME |
| `src/macos` | everything macOS needs, through Apple's own C and Objective-C interfaces |
| `src/urls.rs` | matching the address against the vault |
| `src/vault.rs` | `rbw` access |

To release a version, update `Cargo.toml` and `Cargo.lock`, merge, then push a signed tag. A GitHub Action runs the tests and publishes the release with the source archive that the AUR package downloads:

```sh
git tag -s v0.3.0 -m "waywarden 0.3.0"
git push origin v0.3.0
```

## License

[MIT](LICENSE)

# Zenith release notes

## Zenith 0.1.0 (2026-11-26)

First public release of Zenith under the GNU General Public License v3.0 (`LICENSE`): a Rust core and thin native window with plain web faces, built for Linux (`x86_64`) and Windows (`x86_64`).

### Core and storage (`zenith-core`, `zenithd`)
- **One-move undo store:** immutable version folders, atomic pointer flips, data snapshots, rollback and roll forward without losing data, store file locks, and crash recovery (`zenithd recover` and script-free `/recovery`), verified across randomised crash sweeps and 300 live `SIGKILL` rounds.
- **Settings and restorable history:** settings registry versioned inside the store, 200-step undo/redo across restarts, `History` dialog grouped by day showing who made each change (`you`, `ask`, `wish`, `restore`, `reset` or another device), one-move `Restore to here` and `Reset to defaults`, and a subtle changed-from-default dot.
- **Ask that acts (`Ctrl+K`):** keyboard-aware typo tolerance, a built-in maths, percentage and unit calculator (no `eval`), a whole-word `Do` group that changes settings or runs actions safely, and local HMAC-keyed learned search picks (`What Zenith learnt`).
- **Wishes that come true (`Change this`):** splits plain-English wishes into clauses, previews `Ready now`, `Already`, clashes and saved wishes live as you type, and applies ready changes in one undoable step.
- **Passcode and behaviour sign-in:** PBKDF2-HMAC-SHA256 passcode lock (600,000 rounds, saved steady-clock waits after wrong tries, terminal `zenithd signin-reset`), plus an opt-in local typing-and-pointer rhythm model (`0600` numbers only, see-and-delete page) that gates careful actions or locks when unfamiliar.
- **Paired device reach (opt-in):** `Devices and reach` opens a second port for home-network and Tailscale phones/browsers only, with single-use 6-digit + QR pairing codes and `SHA-256` device tokens (`reach.lan`, off by default).
- **Music and Forge bridge:** local audio folder browsing and byte-range streaming gated strictly on `Sound: Full` (silent by default); read-only bridge listing Forge apps and framing running ones with Zenith's live theme and an unsaved-work prompt.

### Window and faces (`zenith-host`, `zenith-ui`, `zenith-shell`)
- **Thin desktop window:** `zenith-host` (`wry` over WebKitGTK on Linux and Edge WebView2 on Windows) starts `zenithd` on demand, supervises and restarts it if stopped, checks framed apps for unsaved work before closing, and installs a Linux desktop entry (`--install-desktop`).
- **Eight looks and four arrangements:** OKLCH token engine with contrast-checked light, dark and wallpaper-tint modes; switchable looks (`Zenith`, `Abyss`, `Corona`, `Hive`, `Nacre`, `Khora`, `Solis`, `Chiral` with bundled SIL OFL `Adwaita Sans`, `Space Grotesk` and `Readex Pro` fonts); switchable arrangements (`Default`, `Oculus`, `Stratum`, `Meridian`); and a `<= 640px` phone layout.
- **Relocatable builds:** Linux (`zenith-0.1.0-linux-x86_64.tar.gz`) and Windows (`zenith-0.1.0-windows-x86_64.zip`) bundles find their faces and registries relative to the binary with no build-machine paths embedded.

### Known limits in 0.1.0
- Builds are not code-signed yet; Windows SmartScreen may ask for confirmation on first run.
- `zenithd import --dry-run` previews Forge settings without writing; live import waits on confirmation.
- `corner-shape` squircle and scoop geometry renders in Chromium/Edge WebView2 and falls back to rounded corners in WebKitGTK.

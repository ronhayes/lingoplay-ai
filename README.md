<p align="center">
  <img src="src-tauri/icons/icon.png" alt="LingoPlay AI logo" width="160" />
</p>

<h1 align="center">LingoPlay AI — Desktop</h1>

<p align="center">Live subtitles in your language for Grand Theft Auto VI, read straight from the screen.</p>

---

## What it does

- Reads the game's **subtitles and instructions** and shows them translated, in an overlay or in OBS.
- Translates **game screens** too (menus, mission results, captions), as support for each one arrives
  through automatic updates.
- Works with a **game window**, a **capture card**, or an **OBS source**. It never touches the game.
- Plays **Xbox remote play inside the app** (Windows and macOS): Microsoft's own web player in a window of
  VI Translator, signed in on Microsoft's page, with a controller on the PC. It keeps playing while the app is in front.
- Reads just the **game's part of another app's window** (a streaming or upscaling app with its own panels),
  and draws the translations over **the window you watch**, even when the picture is read elsewhere.
- Sends the game with its translations as a **webcam** to other apps (Discord, Zoom, a streaming app), through
  the *OBS Virtual Camera* that OBS Studio installs (Windows).
- Keeps highlighted words in their **colours** and button **icons** in place.
- With a capture card, plays the **card's sound** on the PC, and shows its picture full screen at the card's frame rate.
- **Snapshot** translates the whole picture at once, from a button or your own **keyboard shortcut** pressed in the game.
- Shows the live translations on a **phone or tablet** on your home network (Show on tab, off by default).
- **Updates itself**: when a new version is out it asks first, then checks its signature and restarts.

## Languages

- **Translation:** Arabic, Hindi, Bengali, Urdu, Indonesian, Turkish, Vietnamese, Persian, Thai,
  Tamil, Telugu, Marathi, Ukrainian, Dutch, Filipino, Malay, Swahili, Romanian, Greek, Czech.
- **Translators:** free offline model (some languages), DeepL, Azure, Google, LibreTranslate, Claude or ChatGPT.
- **App interface:** 33 languages, including right-to-left layouts.

## Download

Get the installer for your system from the [latest release](https://github.com/vi-translator/vi-translator-desktop/releases/latest):

| System | File |
|---|---|
| Windows 10/11 (x64) | `lingoplay-ai-windows-x64.exe` (NSIS installer; the portable `lingoplay-ai-windows-x64.exe` is also attached) |
| macOS 11+ (Apple silicon) | `lingoplay-ai-macos-arm64.dmg` (drag *LingoPlay AI.app* into Applications) |
| macOS 11+ (Apple and Intel) | `lingoplay-ai-macos-universal.dmg`, when the universal build succeeds |

- **macOS**: the app is signed ad hoc, so allow it in *System Settings > Privacy & Security* on first
  launch. Window capture needs the *Screen Recording* permission. The macOS build has not yet been
  tested on a physical Mac; please report anything that behaves differently there.
- **In-app updates are off in this build**: download a new release from the link above. This keeps the
  custom Persian build from being overwritten by upstream VI Translator releases.

## Getting started

1. Run the app.
2. **Source** tab: pick the game window, capture card or OBS source, or *Xbox (in VI Translator)*.
3. **Translator** tab: pick your language and a translation service.
4. **Game profile** tab: choose *Grand Theft Auto VI*.

## Privacy

The app sends nothing about you or what you play. It only downloads: translations from the project
server, and new versions from GitHub (checked every hour). The text it reads stays on your PC,
except what goes to the translation service you pick in the Translator tab (the free offline one
sends nothing at all), and a snapshot's picture when you choose a service that reads pictures.

The phone page is only served on your home network, and only while you have it turned on; open it
by the address the app shows (the PC's IP address), not a name.

## Build

- **Windows:** Rust (MSVC) and the Visual Studio C++ build tools.
- **Linux:** Rust and the packages listed in [`.github/workflows/release.yml`](.github/workflows/release.yml)
  (WebKitGTK, Tesseract, PipeWire, V4L2 …).
- **macOS:** Rust and the Xcode command-line tools; Node.js for the Tauri CLI.

```sh
cargo run                  # run (debug)
cargo build --release      # target/release/lingoplay-ai(.exe)
cargo test                 # the app and its core (178 tests)
```

A Windows NSIS installer, a macOS `.dmg` and the bare executables are built with the Tauri CLI:

```sh
# Windows
cd src-tauri && npx @tauri-apps/cli@2 build

# macOS (universal: Apple silicon + Intel)
rustup target add aarch64-apple-darwin x86_64-apple-darwin
cd src-tauri && npx @tauri-apps/cli@2 build --target universal-apple-darwin
```

The reading and translating live in [`core/`](core/README.md) (`vi-translator-core`), shared with
the phone apps through its UniFFI layer (`core/ffi`); `src-tauri` is the desktop app around it.

Releases are built by [`.github/workflows/release.yml`](.github/workflows/release.yml): run it from
the Actions tab (choose the version, tick *publish* to create a GitHub Release) or push a `vX.Y.Z`
tag. It builds and tests on both systems first, then attaches the Windows installer and the macOS
`.dmg`. No signing secret is required because in-app updates are disabled in this build.

## Licence

GNU Affero General Public License v3.0 ([LICENSE](LICENSE)), for the app and its core: PS5 remote play
comes from [chiaki-ng](https://github.com/streetpea/chiaki-ng), which is under the same licence.
Versions up to 1.3.9 were released under the MIT License.

## Credits

- Included fonts (Lalezar, Changa, Cairo, Tajawal, Noto Sans Arabic, Vazirmatn) are under the SIL Open
  Font License.
- The offline translator uses OPUS-MT models by Helsinki-NLP (ONNX exports by Xenova) for Arabic,
  Hindi, Indonesian, Vietnamese, Ukrainian, Dutch, Romanian and Czech.
- Persian uses NLLB-200 (distilled 600M) by Meta, through Xenova's ONNX export. NLLB-200 is under
  **CC BY-NC 4.0**: it may not be used for commercial purposes. The model is downloaded by the app
  on first use and is not part of this repository.

---

<sub>VI Translator is an unofficial fan project, not affiliated with or endorsed by Rockstar Games
or Take-Two Interactive. "Grand Theft Auto" and "GTA" are trademarks of Take-Two Interactive Software, Inc.</sub>

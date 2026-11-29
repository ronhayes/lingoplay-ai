<p align="center">
  <img src="src-tauri/icons/icon.png" alt="LingoPlay AI logo" width="160" />
</p>

<h1 align="center">LingoPlay AI â€” Desktop</h1>

<p align="center">
  <a href="#english">English</a> آ· <a href="#ظپط§ط±ط³غŒ">ظپط§ط±ط³غŒ</a> آ·
  <a href="https://ronhayes.github.io/lingoplay-ai/">Website / ط³ط§غŒطھ</a>
</p>

<p align="center">Live subtitles in your language, read straight from the screen.</p>

---

<a id="english"></a>

## English

### What it does

- Reads **subtitles and on-screen instructions** from a game window, a capture card, or an OBS source, then shows them translated in an overlay, in OBS, or on a phone/tablet on your home network.
- Handles **game screens** too: menus, mission results and captions. A **Snapshot** button (or your own hotkey) translates the whole picture at once.
- Keeps highlighted words in their **colours** and button **icons** in place. Image settings are **preview-only**: OCR always reads the untouched full-size frame.
- Translators: free offline model, DeepL, Azure, Google, LibreTranslate, Claude or ChatGPT. Persian offline translation uses `Xenova/nllb-200-distilled-600M` (**CC BY-NC 4.0**, non-commercial only).
- **PS5 remote play** runs inside the app through the bundled chiaki-ng submodule on Windows and macOS. The upstream native Xbox/streaming stack is **not** part of this fork.
- Windows: HDR screens are captured in FP16 and tone-mapped so coloured highlights stay coloured. macOS: Retina overlay coordinates are corrected. TV discovery checks every home network (Wi-Fi and Ethernet), not only the internet route.

### Download

Version **2.0.1** â€” [latest release](https://github.com/ronhayes/lingoplay-ai/releases/latest):

| System | File |
|---|---|
| Windows 10/11 (x64) | `lingoplay-ai-windows-x64-setup.exe` (NSIS installer) |
| Windows 10/11 (x64) | `lingoplay-ai-windows-x64.exe` (portable) |
| macOS 11+ (Apple silicon) | `lingoplay-ai-macos-arm64.dmg` |
| macOS 11+ (Apple silicon + Intel) | `lingoplay-ai-macos-universal.dmg` (built when the universal job succeeds) |

- **macOS**: the app is ad-hoc signed, so allow it in *System Settings â†’ Privacy & Security* on first launch. Screen/window capture needs *Screen Recording* permission. The macOS build is produced on a GitHub macOS runner and has not been verified on a physical Mac by the maintainer.
- **In-app updates are enabled.** The app checks only `ronhayes/lingoplay-ai` releases, and installs a signed update (Ed25519, public key built into the app). Upstream VI Translator releases can never overwrite this Persian fork. On Windows the app replaces itself and restarts; on macOS (a `.dmg` app) the update button opens the new DMG's release page because a running `.app` cannot replace its own signature.

### Getting started

1. Run the app.
2. **Source** tab: pick a game window, capture card, OBS source, PS5, or a screen.
3. **Translator** tab: choose your language and a translation service.
4. **Game profile** tab: choose *Grand Theft Auto VI*.
5. **Image** tab: set preview width and other preview options. OCR still uses the original full-size frame.

### Privacy

The app does not send analytics or telemetry. Read text stays on your PC except what is sent to the translation service you choose (the offline model sends nothing). A snapshot picture is sent only when you choose a service that reads pictures. The phone page is served only on your home network and only while you have it enabled.

### Build and test

- **Windows:** Rust (MSVC) + Visual Studio C++ build tools.
- **macOS:** Rust + Xcode command-line tools + Node.js.
- **Linux:** Rust and the system packages listed in [`.github/workflows/release.yml`](.github/workflows/release.yml).

```sh
cargo test --workspace          # 191 passed, 5 ignored
cargo build --release

# Windows installer
cd src-tauri && npx @tauri-apps/cli@2 build

# macOS universal image (on a Mac)
rustup target add aarch64-apple-darwin x86_64-apple-darwin
cd src-tauri && npx @tauri-apps/cli@2 build --target universal-apple-darwin
```

Releases are built by [`.github/workflows/release.yml`](.github/workflows/release.yml): push a `vX.Y.Z` tag or run the workflow manually and tick *publish*. It tests and bundles both Windows and macOS, then creates the GitHub Release. The multilingual site in [`docs/`](docs/) is deployed by [`.github/workflows/pages.yml`](.github/workflows/pages.yml).

### Licence and credits

GNU Affero General Public License v3.0 ([LICENSE](LICENSE)). See [NOTICE.md](NOTICE.md) for upstream attribution, fonts, model licences and trademarks. Versions up to 1.3.9 of the original project were MIT licensed.

---

<a id="ظپط§ط±ط³غŒ"></a>

## ظپط§ط±ط³غŒ

### ط§غŒظ† ظ†ط±ظ…ط§ظپط²ط§ط± ع†ظ‡ ظ…غŒع©ظ†ط¯

- **ط²غŒط±ظ†ظˆغŒط³ظ‡ط§ ظˆ ط¯ط³طھظˆط±ط§ظ„ط¹ظ…ظ„ظ‡ط§غŒ ط¯ط§ط®ظ„ ط¨ط§ط²غŒ** ط±ط§ ط§ط² ظ¾ظ†ط¬ط±ظ‡ظ” ط¨ط§ط²غŒطŒ ع©ط§ط±طھ طھطµظˆغŒط± غŒط§ ظ…ظ†ط¨ط¹ OBS ظ…غŒط®ظˆط§ظ†ط¯ ظˆ طھط±ط¬ظ…ظ‡ط´ط¯ظ‡ ط¯ط± ط±ظˆط¨غŒظ†ظ‡طŒ ط¯ط± OBS غŒط§ ط±ظˆغŒ طھظ„ظپظ†/طھط¨ظ„طھ ط´ط¨ع©ظ‡ظ” ط®ط§ظ†ظ‡ ظ†ط´ط§ظ† ظ…غŒط¯ظ‡ط¯.
- **طµظپط­ظ‡ظ‡ط§غŒ ط¨ط§ط²غŒ** ط´ط§ظ…ظ„ ظ…ظ†ظˆظ‡ط§طŒ ظ†طھط§غŒط¬ ظ…ط£ظ…ظˆط±غŒطھ ظˆ ظ…طھظ†ظ‡ط§غŒ ط±ظˆغŒ طھطµظˆغŒط± ط±ط§ ظ‡ظ… ظ¾ظˆط´ط´ ظ…غŒط¯ظ‡ط¯. ط¯ع©ظ…ظ‡ظ” **ط§ط³ظ†ظ¾ط´ط§طھ** غŒط§ ع©ظ„غŒط¯ ظ…غŒط§ظ†ط¨ط± ط¯ظ„ط®ظˆط§ظ‡طŒ ع©ظ„ طھطµظˆغŒط± ط±ط§ غŒع©ط¬ط§ طھط±ط¬ظ…ظ‡ ظ…غŒع©ظ†ط¯.
- ط±ظ†ع¯ ع©ظ„ظ…ط§طھ ط¨ط±ط¬ط³طھظ‡ ظˆ **ط¢غŒع©ظˆظ†ظ‡ط§غŒ ط¯ع©ظ…ظ‡ظ‡ط§** ط­ظپط¸ ظ…غŒط´ظˆظ†ط¯. طھظ†ط¸غŒظ…ط§طھ طھطµظˆغŒط± ظپظ‚ط· ط±ظˆغŒ **ظ¾غŒط´ظ†ظ…ط§غŒط´** ط§ط«ط± ظ…غŒع¯ط°ط§ط±ظ†ط¯ط› OCR ظ‡ظ…غŒط´ظ‡ ظپط±غŒظ… ط§طµظ„غŒ ظˆ ط¯ط³طھظ†ط®ظˆط±ط¯ظ‡ ط±ط§ ظ…غŒط®ظˆط§ظ†ط¯.
- ظ…ظˆطھظˆط±ظ‡ط§غŒ طھط±ط¬ظ…ظ‡: ظ…ط¯ظ„ ط¢ظپظ„ط§غŒظ† ط±ط§غŒع¯ط§ظ†طŒ DeepLطŒ AzureطŒ GoogleطŒ LibreTranslateطŒ Claude غŒط§ ChatGPT. طھط±ط¬ظ…ظ‡ظ” ظپط§ط±ط³غŒ ط¢ظپظ„ط§غŒظ† ط§ط² `Xenova/nllb-200-distilled-600M` ط§ط³طھظپط§ط¯ظ‡ ظ…غŒع©ظ†ط¯ (**CC BY-NC 4.0**طŒ ظپظ‚ط· ط¨ط±ط§غŒ ط§ط³طھظپط§ط¯ظ‡ظ” ط؛غŒط±طھط¬ط§ط±غŒ).
- **ط§ط¬ط±ط§غŒ ط§ط²ط±ط§ظ‡ط¯ظˆط± PS5** ط¯ط± ط¯ط§ط®ظ„ ظ†ط±ظ…ط§ظپط²ط§ط± ط§ط² ط·ط±غŒظ‚ ظ…ط§عکظˆظ„ chiaki-ng ط±ظˆغŒ ظˆغŒظ†ط¯ظˆط² ظˆ ظ…ع© ط§ط¬ط±ط§ ظ…غŒط´ظˆط¯. ط§ط³طھع© ط¨ظˆظ…غŒ Xbox/ط§ط³طھط±غŒظ… upstream ط¯ط± ط§غŒظ† ظپظˆط±ع© ظˆط¬ظˆط¯ ظ†ط¯ط§ط±ط¯.
- ظˆغŒظ†ط¯ظˆط²: طµظپط­ظ‡ظ‡ط§غŒ HDR ط¨ط§ FP16 ع¯ط±ظپطھظ‡ ظˆ ط¨ظ‡ SDR طھط¨ط¯غŒظ„ ظ…غŒط´ظˆظ†ط¯ طھط§ ط±ظ†ع¯ ظ†ظ‚ط§ط· ط±ظˆط´ظ† ط­ظپط¸ ط´ظˆط¯. ظ…ع©: ظ…ط®طھطµط§طھ ط±ظˆط¨غŒظ†ظ‡ ط¯ط± Retina ط§طµظ„ط§ط­ ط´ط¯ظ‡ط§ط³طھ. ط¬ط³طھط¬ظˆغŒ طھظ„ظˆغŒط²غŒظˆظ† طھظ…ط§ظ… ط´ط¨ع©ظ‡ظ‡ط§غŒ ط®ط§ظ†ظ‡ (Wi-Fi ظˆ Ethernet) ط±ط§ ط¨ط±ط±ط³غŒ ظ…غŒع©ظ†ط¯طŒ ظ†ظ‡ ظپظ‚ط· ظ…ط³غŒط± ط§غŒظ†طھط±ظ†طھ.

### ط¯ط§ظ†ظ„ظˆط¯

ظ†ط³ط®ظ‡ظ” **2.0.0** â€” [ط¢ط®ط±غŒظ† ط§ظ†طھط´ط§ط±](https://github.com/ronhayes/lingoplay-ai/releases/latest):

| ط³غŒط³طھظ… | ظپط§غŒظ„ |
|---|---|
| ظˆغŒظ†ط¯ظˆط² غ±غ°/غ±غ± (x64) | `lingoplay-ai-windows-x64-setup.exe` (ظ†طµط¨ع©ظ†ظ†ط¯ظ‡ NSIS) |
| ظˆغŒظ†ط¯ظˆط² غ±غ°/غ±غ± (x64) | `lingoplay-ai-windows-x64.exe` (ظ‚ط§ط¨ظ„ط­ظ…ظ„) |
| ظ…ع© غ±غ±+ (Apple Silicon) | `lingoplay-ai-macos-arm64.dmg` |
| ظ…ع© غ±غ±+ (Apple + Intel) | `lingoplay-ai-macos-universal.dmg` (ط¯ط± طµظˆط±طھ ظ…ظˆظپظ‚غŒطھ ط¨غŒظ„ط¯ universal) |

- **ظ…ع©**: ط§ظ¾ ط¨ظ‡آ­طµظˆط±طھ ad-hoc ط§ظ…ط¶ط§ ط´ط¯ظ‡ ط§ط³طھط› ط¨ط§ط± ط§ظˆظ„ ط¢ظ† ط±ط§ ط§ط² *طھظ†ط¸غŒظ…ط§طھ ط³غŒط³طھظ… â†گ ط­ط±غŒظ… ط®طµظˆطµغŒ ظˆ ط§ظ…ظ†غŒطھ* ط§ط¬ط§ط²ظ‡ ط¯ظ‡غŒط¯. ط¶ط¨ط· طµظپط­ظ‡ ظ†غŒط§ط² ط¨ظ‡ ظ…ط¬ظˆط² *Screen Recording* ط¯ط§ط±ط¯. ط¨غŒظ„ط¯ ظ…ع© ط±ظˆغŒ GitHub runner ط³ط§ط®طھظ‡ ظ…غŒآ­ط´ظˆط¯ ظˆ ط±ظˆغŒ ظ…ع© ظپغŒط²غŒع©غŒ طھظˆط³ط· ظ†ع¯ظ‡ط¯ط§ط±ظ†ط¯ظ‡ طھط³طھ ظ†ط´ط¯ظ‡ ط§ط³طھ.
- **ط¢ظ¾ط¯غŒطھ ط¯ط§ط®ظ„آ­ط¨ط±ظ†ط§ظ…ظ‡ ظپط¹ط§ظ„ ط§ط³طھ.** ط¨ط±ظ†ط§ظ…ظ‡ ظپظ‚ط· ط§ظ†طھط´ط§ط±ظ‡ط§غŒ ظ…ط®ط²ظ† `ronhayes/lingoplay-ai` ط±ط§ ط¨ط±ط±ط³غŒ ظ…غŒآ­ع©ظ†ط¯ ظˆ ط¢ظ¾ط¯غŒطھ ط§ظ…ط¶ط§آ­ط´ط¯ظ‡ (Ed25519طŒ ع©ظ„غŒط¯ ط¹ظ…ظˆظ…غŒ ط¯ط§ط®ظ„ ط¨ط±ظ†ط§ظ…ظ‡) ط±ط§ ظ†طµط¨ ظ…غŒآ­ع©ظ†ط¯. ط§ظ†طھط´ط§ط±ظ‡ط§غŒ upstream VI Translator ظ‡ط±ع¯ط² ظ†ظ…غŒطھظˆط§ظ†ظ†ط¯ ط§غŒظ† ظپظˆط±ع© ظپط§ط±ط³غŒ ط±ط§ ظ¾ط§ع© ع©ظ†ظ†ط¯. ط¯ط± ظˆغŒظ†ط¯ظˆط² ط¨ط±ظ†ط§ظ…ظ‡ ط®ظˆط¯ط´ ط±ط§ ط¬ط§غŒع¯ط²غŒظ† ظˆ ط±ط§ظ‡آ­ط§ظ†ط¯ط§ط²غŒ ظ…ط¬ط¯ط¯ ظ…غŒآ­ع©ظ†ط¯ط› ط¯ط± ظ…ع© (ط§ظ¾ DMG) ط¯ع©ظ…ظ‡ظ” ط¢ظ¾ط¯غŒطھ طµظپط­ظ‡ظ” DMG ط¬ط¯غŒط¯ ط±ط§ ط¨ط§ط² ظ…غŒآ­ع©ظ†ط¯طŒ ع†ظˆظ† ط§ظ¾ ط¯ط± ط­ط§ظ„ ط§ط¬ط±ط§ ظ†ظ…غŒطھظˆط§ظ†ط¯ ط§ظ…ط¶ط§غŒ ط®ظˆط¯ط´ ط±ط§ ط¬ط§غŒع¯ط²غŒظ† ع©ظ†ط¯.

### ط´ط±ظˆط¹ ط³ط±غŒط¹

1. ظ†ط±ظ…ط§ظپط²ط§ط± ط±ط§ ط§ط¬ط±ط§ ع©ظ†غŒط¯.
2. طھط¨ **ظ…ظ†ط¨ط¹**: ظ¾ظ†ط¬ط±ظ‡ظ” ط¨ط§ط²غŒطŒ ع©ط§ط±طھ طھطµظˆغŒط±طŒ ظ…ظ†ط¨ط¹ OBSطŒ PS5 غŒط§ طµظپط­ظ‡ ط±ط§ ط§ظ†طھط®ط§ط¨ ع©ظ†غŒط¯.
3. طھط¨ **ظ…طھط±ط¬ظ…**: ط²ط¨ط§ظ† ظˆ ط³ط±ظˆغŒط³ طھط±ط¬ظ…ظ‡ ط±ط§ ظ…ط´ط®طµ ع©ظ†غŒط¯.
4. طھط¨ **ظ¾ط±ظˆظپط§غŒظ„ ط¨ط§ط²غŒ**: *Grand Theft Auto VI* ط±ط§ ط§ظ†طھط®ط§ط¨ ع©ظ†غŒط¯.
5. طھط¨ **طھطµظˆغŒط±**: ط¹ط±ط¶ ظ¾غŒط´ظ†ظ…ط§غŒط´ ظˆ ع¯ط²غŒظ†ظ‡ظ‡ط§غŒ ط¢ظ†ط±ط§ طھظ†ط¸غŒظ… ع©ظ†غŒط¯ط› OCR ط¨ط§ط² ظ‡ظ… ط§ط² ظپط±غŒظ… ط§طµظ„غŒ ظ…غŒط®ظˆط§ظ†ط¯.

### ط­ط±غŒظ… ط®طµظˆطµغŒ

ظ‡غŒع† ع¯ظˆظ†ظ‡ analytics غŒط§ telemetrغŒ ظپط±ط³طھط§ط¯ظ‡ ظ†ظ…غŒط´ظˆط¯. ظ…طھظ† ط®ظˆط§ظ†ط¯ظ‡ط´ط¯ظ‡ ط¬ط² ط¢ظ†ع†ظ‡ ط¨ظ‡ ط³ط±ظˆغŒط³ طھط±ط¬ظ…ظ‡ظ” ط§ظ†طھط®ط§ط¨غŒ ط´ظ…ط§ ظپط±ط³طھط§ط¯ظ‡ ظ…غŒط´ظˆط¯طŒ ط±ظˆغŒ ط±ط§غŒط§ظ†ظ‡ظ” ط´ظ…ط§ ظ…غŒظ…ط§ظ†ط¯ (ظ…ط¯ظ„ ط¢ظپظ„ط§غŒظ† ع†غŒط²غŒ ط§ط±ط³ط§ظ„ ظ†ظ…غŒع©ظ†ط¯). طھطµظˆغŒط± ط§ط³ظ†ظ¾ط´ط§طھ طھظ†ظ‡ط§ ط²ظ…ط§ظ†غŒ ظپط±ط³طھط§ط¯ظ‡ ظ…غŒط´ظˆط¯ ع©ظ‡ ط³ط±ظˆغŒط³ ط§ظ†طھط®ط§ط¨غŒط´ط¯ظ‡ طھطµظˆغŒط± ط¨ط®ظˆط§ظ†ط¯. طµظپط­ظ‡ظ” طھظ„ظپظ† ظپظ‚ط· ط±ظˆغŒ ط´ط¨ع©ظ‡ظ” ط®ط§ظ†ظ‡ ظˆ ظپظ‚ط· ط²ظ…ط§ظ†غŒ ع©ظ‡ ط¢ظ†ط±ط§ ط±ظˆط´ظ† ع©ط±ط¯ظ‡ط§غŒط¯ ط¯ط± ط¯ط³طھط±ط³ ط§ط³طھ.

### ط³ط§ط®طھ ظˆ طھط³طھ

```sh
cargo test --workspace          # غ±غ¹غ± طھط³طھ ظ…ظˆظپظ‚طŒ غµ ظ†ط§ط¯غŒط¯ظ‡ع¯ط±ظپطھظ‡ط´ط¯ظ‡
cargo build --release
```

releaseظ‡ط§ طھظˆط³ط· [`.github/workflows/release.yml`](.github/workflows/release.yml) ط³ط§ط®طھظ‡ ظ…غŒط´ظˆظ†ط¯: tagط§غŒ ظ…ط§ظ†ظ†ط¯ `v2.0.1` ظپط´ط§ط± ط¯ظ‡غŒط¯ غŒط§ workflow ط±ط§ ط§ط¬ط±ط§ ظˆ ع¯ط²غŒظ†ظ‡ظ” *publish* ط±ط§ طھغŒع© ط¨ط²ظ†غŒط¯. ط³ط§غŒطھ ع†ظ†ط¯ط²ط¨ط§ظ†ظ‡ ط¯ط± [`docs/`](docs/) طھظˆط³ط· [`.github/workflows/pages.yml`](.github/workflows/pages.yml) ظ…ظ†طھط´ط± ظ…غŒط´ظˆط¯.

### ظ…ط¬ظˆط² ظˆ ط§ط¹طھط¨ط§ط±ط§طھ

ظ¾ط±ظˆط§ظ†ظ‡ظ” **GNU AGPL v3.0** ([LICENSE](LICENSE)). ط¬ط²ط¦غŒط§طھ ظ…ظ†ط¨ط¹طŒ ظپظˆظ†طھظ‡ط§طŒ ظ…ط¬ظˆط² ظ…ط¯ظ„ظ‡ط§ ظˆ ط¹ظ„ط§ط¦ظ… طھط¬ط§ط±غŒ ط¯ط± [NOTICE.md](NOTICE.md) ط¢ظ…ط¯ظ‡ط§ط³طھ. ظ†ط³ط®ظ‡ظ‡ط§غŒ طھط§ 1.3.9 ظ¾ط±ظˆعکظ‡ظ” ط§طµظ„غŒ طھط­طھ MIT ط¨ظˆط¯ظ†ط¯.

---

<sub>VI Translator / LingoPlay AI an unofficial fan project, not affiliated with or endorsed by Rockstar Games, Take-Two Interactive, Microsoft, Sony or Meta. "Grand Theft Auto" and "GTA" are trademarks of Take-Two Interactive Software, Inc.</sub>

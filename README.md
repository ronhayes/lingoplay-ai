<p align="center">
  <img src="src-tauri/icons/icon.png" alt="LingoPlay AI logo" width="160" />
</p>

<h1 align="center">LingoPlay AI — Desktop</h1>

<p align="center">
  <a href="#english">English</a> · <a href="#فارسی">فارسی</a> ·
  <a href="https://ronhayes.github.io/lingoplay-ai/">Website / سایت</a>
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

Version **2.0.0** — [latest release](https://github.com/ronhayes/lingoplay-ai/releases/latest):

| System | File |
|---|---|
| Windows 10/11 (x64) | `lingoplay-ai-windows-x64-setup.exe` (NSIS installer) |
| Windows 10/11 (x64) | `lingoplay-ai-windows-x64.exe` (portable) |
| macOS 11+ (Apple silicon) | `lingoplay-ai-macos-arm64.dmg` |
| macOS 11+ (Apple silicon + Intel) | `lingoplay-ai-macos-universal.dmg` (built when the universal job succeeds) |

- **macOS**: the app is ad-hoc signed, so allow it in *System Settings → Privacy & Security* on first launch. Screen/window capture needs *Screen Recording* permission. The macOS build is produced on a GitHub macOS runner and has not been verified on a physical Mac by the maintainer.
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

<a id="فارسی"></a>

## فارسی

### این نرمافزار چه میکند

- **زیرنویسها و دستورالعملهای داخل بازی** را از پنجرهٔ بازی، کارت تصویر یا منبع OBS میخواند و ترجمهشده در روبینه، در OBS یا روی تلفن/تبلت شبکهٔ خانه نشان میدهد.
- **صفحههای بازی** شامل منوها، نتایج مأموریت و متنهای روی تصویر را هم پوشش میدهد. دکمهٔ **اسنپشات** یا کلید میانبر دلخواه، کل تصویر را یکجا ترجمه میکند.
- رنگ کلمات برجسته و **آیکونهای دکمهها** حفظ میشوند. تنظیمات تصویر فقط روی **پیشنمایش** اثر میگذارند؛ OCR همیشه فریم اصلی و دستنخورده را میخواند.
- موتورهای ترجمه: مدل آفلاین رایگان، DeepL، Azure، Google، LibreTranslate، Claude یا ChatGPT. ترجمهٔ فارسی آفلاین از `Xenova/nllb-200-distilled-600M` استفاده میکند (**CC BY-NC 4.0**، فقط برای استفادهٔ غیرتجاری).
- **اجرای ازراهدور PS5** در داخل نرمافزار از طریق ماژول chiaki-ng روی ویندوز و مک اجرا میشود. استک بومی Xbox/استریم upstream در این فورک وجود ندارد.
- ویندوز: صفحههای HDR با FP16 گرفته و به SDR تبدیل میشوند تا رنگ نقاط روشن حفظ شود. مک: مختصات روبینه در Retina اصلاح شدهاست. جستجوی تلویزیون تمام شبکههای خانه (Wi-Fi و Ethernet) را بررسی میکند، نه فقط مسیر اینترنت.

### دانلود

نسخهٔ **2.0.0** — [آخرین انتشار](https://github.com/ronhayes/lingoplay-ai/releases/latest):

| سیستم | فایل |
|---|---|
| ویندوز ۱۰/۱۱ (x64) | `lingoplay-ai-windows-x64-setup.exe` (نصبکننده NSIS) |
| ویندوز ۱۰/۱۱ (x64) | `lingoplay-ai-windows-x64.exe` (قابلحمل) |
| مک ۱۱+ (Apple Silicon) | `lingoplay-ai-macos-arm64.dmg` |
| مک ۱۱+ (Apple + Intel) | `lingoplay-ai-macos-universal.dmg` (در صورت موفقیت بیلد universal) |

- **مک**: اپ به­صورت ad-hoc امضا شده است؛ بار اول آن را از *تنظیمات سیستم ← حریم خصوصی و امنیت* اجازه دهید. ضبط صفحه نیاز به مجوز *Screen Recording* دارد. بیلد مک روی GitHub runner ساخته می­شود و روی مک فیزیکی توسط نگهدارنده تست نشده است.
- **آپدیت داخل­برنامه فعال است.** برنامه فقط انتشارهای مخزن `ronhayes/lingoplay-ai` را بررسی می­کند و آپدیت امضا­شده (Ed25519، کلید عمومی داخل برنامه) را نصب می­کند. انتشارهای upstream VI Translator هرگز نمیتوانند این فورک فارسی را پاک کنند. در ویندوز برنامه خودش را جایگزین و راه­اندازی مجدد می­کند؛ در مک (اپ DMG) دکمهٔ آپدیت صفحهٔ DMG جدید را باز می­کند، چون اپ در حال اجرا نمیتواند امضای خودش را جایگزین کند.

### شروع سریع

1. نرمافزار را اجرا کنید.
2. تب **منبع**: پنجرهٔ بازی، کارت تصویر، منبع OBS، PS5 یا صفحه را انتخاب کنید.
3. تب **مترجم**: زبان و سرویس ترجمه را مشخص کنید.
4. تب **پروفایل بازی**: *Grand Theft Auto VI* را انتخاب کنید.
5. تب **تصویر**: عرض پیشنمایش و گزینههای آنرا تنظیم کنید؛ OCR باز هم از فریم اصلی میخواند.

### حریم خصوصی

هیچ گونه analytics یا telemetrی فرستاده نمیشود. متن خواندهشده جز آنچه به سرویس ترجمهٔ انتخابی شما فرستاده میشود، روی رایانهٔ شما میماند (مدل آفلاین چیزی ارسال نمیکند). تصویر اسنپشات تنها زمانی فرستاده میشود که سرویس انتخابیشده تصویر بخواند. صفحهٔ تلفن فقط روی شبکهٔ خانه و فقط زمانی که آنرا روشن کردهاید در دسترس است.

### ساخت و تست

```sh
cargo test --workspace          # ۱۹۱ تست موفق، ۵ نادیدهگرفتهشده
cargo build --release
```

releaseها توسط [`.github/workflows/release.yml`](.github/workflows/release.yml) ساخته میشوند: tagای مانند `v2.0.0` فشار دهید یا workflow را اجرا و گزینهٔ *publish* را تیک بزنید. سایت چندزبانه در [`docs/`](docs/) توسط [`.github/workflows/pages.yml`](.github/workflows/pages.yml) منتشر میشود.

### مجوز و اعتبارات

پروانهٔ **GNU AGPL v3.0** ([LICENSE](LICENSE)). جزئیات منبع، فونتها، مجوز مدلها و علائم تجاری در [NOTICE.md](NOTICE.md) آمدهاست. نسخههای تا 1.3.9 پروژهٔ اصلی تحت MIT بودند.

---

<sub>VI Translator / LingoPlay AI an unofficial fan project, not affiliated with or endorsed by Rockstar Games, Take-Two Interactive, Microsoft, Sony or Meta. "Grand Theft Auto" and "GTA" are trademarks of Take-Two Interactive Software, Inc.</sub>

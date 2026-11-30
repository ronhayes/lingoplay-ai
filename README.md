<p align="center"><img src="src-tauri/icons/icon.png" alt="LingoPlay AI" width="96"></p>

# LingoPlay AI

**زیرنویس بازی را همان‌جا که بازی می‌کنید بخوانید.** لینگوپلی متن انگلیسی را از تصویر بازی می‌خواند و ترجمه را روی تصویر، در OBS یا روی گوشیِ متصل به شبکهٔ خانگی نشان می‌دهد. نیازی به تغییر فایل‌های بازی نیست.

[سایت فارسی · Website](https://ronhayes.github.io/lingoplay-ai/) · [تازه‌های هر نسخه · Release notes](https://github.com/ronhayes/lingoplay-ai/releases) · [English](#english)

### دانلود و نصب · Downloads

| سیستم / Platform | آخرین نسخهٔ منتشرشده / Latest release |
| --- | --- |
| Windows 10/11 · x64 | [نصاب / Installer](https://github.com/ronhayes/lingoplay-ai/releases/latest/download/lingoplay-ai-windows-x64-setup.exe) · [بدون نصب / Portable](https://github.com/ronhayes/lingoplay-ai/releases/latest/download/lingoplay-ai-windows-x64.exe) |
| macOS · Apple silicon | [ARM64 DMG](https://github.com/ronhayes/lingoplay-ai/releases/latest/download/lingoplay-ai-macos-arm64.dmg) |
| macOS · Intel & Apple silicon | [Universal DMG](https://github.com/ronhayes/lingoplay-ai/releases/latest/download/lingoplay-ai-macos-universal.dmg) |

### هنگام بازی

- **دیالوگ:** پنجرهٔ بازی رایانه یا Steam را به‌عنوان منبع انتخاب کنید. برای کنسول هم می‌توانید از کپچرکارت استفاده کنید.
- **منو و مأموریت:** برای متنی که فقط چند لحظه روی صفحه می‌ماند، با میان‌بر اسنپ‌شات بگیرید و ترجمه را جداگانه بخوانید.
- **ترجمه با سبک دلخواه:** از مدل آفلاین فارسی یا مترجمی مثل DeepL استفاده کنید. برای ساخت واژه‌نامه از نام بازی، یک مدل زبانی محلی یا ابری جداگانه انتخاب کنید.

## English

LingoPlay AI reads English dialogue, menus and mission objectives from the game picture. Keep translated subtitles over the action, send them to OBS, or read them on a second screen over your home network.

Choose a PC game window, a screen or a capture card as your source. Use **Snapshot** for a dense inventory screen, or turn on live translations for dialogue. The offline Persian model and services such as DeepL translate existing text; an optional local or cloud language model can build a game-specific glossary.

On macOS, grant **Screen Recording** permission for screen capture. Builds are ad-hoc signed; macOS may require approval in **Privacy & Security** on first launch.

### مجوز · License

[AGPL-3.0](LICENSE) · [Upstream credits and notices](NOTICE.md). مدل NLLB-200 فقط برای استفادهٔ غیرتجاری است ([CC BY-NC 4.0](https://creativecommons.org/licenses/by-nc/4.0/)). The NLLB model is non-commercial; its license is separate from the app’s.

Independent project; not affiliated with Rockstar Games, Take-Two Interactive, Microsoft, Sony or Meta. *Grand Theft Auto* and *GTA* are trademarks of Take-Two Interactive Software, Inc.

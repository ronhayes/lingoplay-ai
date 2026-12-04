<p align="center"><img src="src-tauri/icons/icon.png" alt="LingoPlay AI" width="96"></p>

# LingoPlay AI

**زیرنویس بازی را همان‌جا که بازی می‌کنید بخوانید.** لینگوپلی متن انگلیسی را از تصویر بازی می‌خواند و ترجمه را روی تصویر، در OBS یا روی گوشیِ متصل به شبکهٔ خانگی نشان می‌دهد. نیازی به تغییر فایل‌های بازی نیست.

[سایت فارسی · Website](https://ronhayes.github.io/lingoplay-ai/) · [تازه‌های هر نسخه · Release notes](https://github.com/ronhayes/lingoplay-ai/releases) · [English](#english)

### دانلود و نصب · Downloads

| سیستم / Platform | آخرین نسخهٔ منتشرشده / Latest release |
| --- | --- |
| Windows 10/11 · x64 | [نصاب / Installer](https://github.com/ronhayes/lingoplay-ai/releases/latest/download/lingoplay-ai-windows-x64-setup.exe) · [بدون نصب / Portable](https://github.com/ronhayes/lingoplay-ai/releases/latest/download/lingoplay-ai-windows-x64.exe) |
| macOS · Apple silicon | [Universal DMG](https://github.com/ronhayes/lingoplay-ai/releases/latest/download/lingoplay-ai-macos-universal.dmg) |
| macOS · Intel & Apple silicon | [Universal DMG](https://github.com/ronhayes/lingoplay-ai/releases/latest/download/lingoplay-ai-macos-universal.dmg) |

### هنگام بازی

- **دیالوگ:** پنجرهٔ بازی رایانه یا Steam را به‌عنوان منبع انتخاب کنید. برای کنسول هم می‌توانید از کپچرکارت استفاده کنید.
- **منو و مأموریت:** برای متنی که فقط چند لحظه روی صفحه می‌ماند، با میان‌بر اسنپ‌شات بگیرید و ترجمه را جداگانه بخوانید.
- **ترجمه با سبک دلخواه:** از مدل آفلاین فارسی یا مترجمی مثل DeepL استفاده کنید. برای ساخت واژه‌نامه از نام بازی، یک مدل زبانی محلی یا ابری جداگانه انتخاب کنید.

### نسخهٔ ۲.۱.۱ — تازه‌ها

- رابط کاربری فقط فارسی با طراحی SOVEREIGN و فونت‌های وزیرمتن، شبنم، مرکزی و گلزار (نام و نمونهٔ فارسی).
- نمایش نرخ فریم با پنج افکت در یک باکس؛ حالت خودکار بالاترین کیفیت پایدار (≥۴۵ فریم) را انتخاب می‌کند.
- منبع کارت کپچر با انتخاب خودکار حالت (۱۰۸۰p / ۲K / ۴K) و نرخ ۳۰ تا ۲۴۰؛ کیفیت تصویر و تخته‌بندی بهینه.
- استودیو تمام‌صفحه با نوار مخفی، باکس ترجمه‌های زنده، بخش پشتیبانی (GitHub) و بازگشت به نسخهٔ قبل.
- ترجمهٔ GTA VI همراه برنامه است (۴۰۹٬۵۲۶ خط)؛ دکمهٔ بازی تا آماده‌شدن ترجمه غیرفعال می‌ماند و اگر بسته نبود، اول دانلود می‌شود.
- خواندن تمام صفحه: همهٔ متن‌های روی تصویر (زیرنویس، منو و راهنما) خط‌به‌خط ترجمه می‌شوند؛ دکمهٔ «تمام صفحه» در تنظیمات ← زیرنویس.
- رفع باگ پیش‌نمایش (پورت/صفحهٔ سفید)، ظاهر زیرنویس و پوشاندن متن انگلیسی.

## English

LingoPlay AI reads English dialogue, menus and mission objectives from the game picture. Keep translated subtitles over the action, send them to OBS, or read them on a second screen over your home network.

Choose a PC game window, a screen or a capture card as your source. Use **Snapshot** for a dense inventory screen, or turn on live translations for dialogue. The offline Persian model and services such as DeepL translate existing text; an optional local or cloud language model can build a game-specific glossary.

On macOS, grant **Screen Recording** permission for screen capture. Builds are ad-hoc signed; macOS may require approval in **Privacy & Security** on first launch.

### مجوز · License

[AGPL-3.0](LICENSE) · [Upstream credits and notices](NOTICE.md). مدل NLLB-200 فقط برای استفادهٔ غیرتجاری است ([CC BY-NC 4.0](https://creativecommons.org/licenses/by-nc/4.0/)). The NLLB model is non-commercial; its license is separate from the app’s.

Independent project; not affiliated with Rockstar Games, Take-Two Interactive, Microsoft, Sony or Meta. *Grand Theft Auto* and *GTA* are trademarks of Take-Two Interactive Software, Inc.
### v2.1.1 highlights

- Persian-only interface with the SOVEREIGN design and bundled Persian fonts: Vazirmatn, Shabnam, Markazi Text and Gulzar.
- FPS badge with five effects in one box; the automatic mode keeps the highest quality that stays at 45+ fps.
- Capture-card source with automatic mode selection (1080p / 2K / 4K) and 30–240 fps; image pipeline optimised.
- Fullscreen studio with a hidden control bar, a live-translations box, a Support section (GitHub) and a roll-back option.
- The GTA VI translation ships with the app (409,526 lines); Play stays disabled until the translation is ready, and a missing pack is downloaded first.
- Whole-screen reading: every text line on the picture (subtitles, menus, prompts) is translated line by line; the "Full screen" button lives in Settings → Subtitles.
- Fixed the preview bugs (port/blank picture), subtitle appearance and the cover-English switch.



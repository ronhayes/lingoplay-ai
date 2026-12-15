<p align="center"><img src="https://ronhayes.github.io/lingoplay-ai/icon.png" alt="LingoPlay AI" width="88"></p>

# LingoPlay AI 2.1.2

لینگوپلی متن انگلیسی بازی را از تصویر پلی‌استیشن ۵ یا ایکس‌باکس سری X و S می‌خواند و ترجمهٔ فارسی را روی تصویر نشان می‌دهد. برنامه روی ویندوز یا مک اجرا می‌شود و فایل‌های بازی را تغییر نمی‌دهد.

[وب‌سایت · Website](https://ronhayes.github.io/lingoplay-ai/) · [انتشار ۲.۱.۲ · Release notes](https://github.com/ronhayes/lingoplay-ai/releases/tag/v2.1.2) · [گزارش مشکل · Report a bug](https://github.com/ronhayes/lingoplay-ai/issues) · [English](#english)

## دانلود · Downloads

| سیستم / Platform | دانلود / Download |
| --- | --- |
| Windows 10/11 · x64 | [نصاب / Installer](https://github.com/ronhayes/lingoplay-ai/releases/latest/download/lingoplay-ai-windows-x64-setup.exe) · [قابل‌حمل / Portable](https://github.com/ronhayes/lingoplay-ai/releases/latest/download/lingoplay-ai-windows-x64.exe) |
| macOS · Apple silicon & Intel | [Universal DMG](https://github.com/ronhayes/lingoplay-ai/releases/latest/download/lingoplay-ai-macos-universal.dmg) |

### راه‌اندازی Grand Theft Auto VI

۱. برنامه را اجرا کنید و تصویر کنسول را به‌عنوان منبع انتخاب کنید.

۲. در مرکز بسته‌ها، بستهٔ فارسی بازی را دانلود کنید. پروفایل تشخیص متن همراه آن نصب می‌شود.

۳. خواندن تمام صفحه یا ناحیه‌های دلخواه مثل زیرنویس، گوشی و راهنما را انتخاب کنید.

**نسخهٔ برنامه ۲.۱.۲ است.** [بستهٔ فارسی ۲.۱.۱](https://github.com/ronhayes/lingoplay-ai/releases/tag/pack-gta6-fa-2.1.1) جداگانه منتشر شده و ۴۷۳٬۶۸۸ ردیف ترجمه و پروفایل OCR نسخهٔ ۱.۱.۱ دارد. برای این بازی فقط از ترجمه‌های داخل بسته استفاده می‌شود.

### تغییرات ۲.۱.۲

- تشخیص بهتر دیالوگ‌های چندخطی، پیام‌های گوشی و راهنمای بالای صفحه
- کاهش لرزش زیرنویس و بهبود نمایش آیکن‌های کنترلر و متن رنگی
- بهبود وضوح پیش‌نمایش کارت کپچر و کاهش پردازش تکراری تصویر

## English

LingoPlay AI reads English text from PlayStation 5 and Xbox Series X|S gameplay and overlays Persian translations on Windows or macOS. Select the console video source, download the game pack in the app, then choose full-screen recognition or specific regions.

**Grand Theft Auto VI** uses only the reviewed Persian pack. Pack 2.1.1 is a separate download with 473,688 translation rows and OCR profile 1.1.1. App 2.1.2 improves wrapped dialogue, phone messages, tutorials, subtitle stability, controller icons and capture preview sharpness.

On macOS, grant Screen Recording permission if you use screen capture.

## سورس و مجوز · Source and license

شاخهٔ `main` برای سایت و اطلاعات انتشار است. برای ساخت برنامه، [سورس نسخهٔ ۲.۱.۲](https://github.com/ronhayes/lingoplay-ai/tree/v2.1.2) را همراه با زیرماژول‌ها دریافت کنید.

`main` hosts the website and release information. For the corresponding desktop source and build instructions, use the release tag:

```sh
git clone --branch v2.1.2 --recurse-submodules https://github.com/ronhayes/lingoplay-ai.git
```

[AGPL-3.0](LICENSE) · [Credits and notices](NOTICE.md) · [NLLB-200 model license: CC BY-NC 4.0](https://creativecommons.org/licenses/by-nc/4.0/)

Independent project; not affiliated with Rockstar Games, Take-Two Interactive, Microsoft, Sony or Meta. Grand Theft Auto and GTA are trademarks of Take-Two Interactive Software, Inc.

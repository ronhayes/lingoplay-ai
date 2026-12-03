# پوشهٔ بازی‌ها · The games folder

هر بازی یک پوشه است؛ افزودن بازی تازه یعنی افزودن یک پوشه — نه تغییر کد.

Each game is one folder: adding a game is adding a folder, not changing code.

```
games/
  gta6/
    meta.json      نام، ژانر، تم و نام فایل کاور (name, genre, theme, cover)
    cover.jpg      کاور بازی (اختیاری؛ jpg/png/webp/svg — optional)
    fa.json        ترجمهٔ بررسی‌شده برای فارسی (reviewed lines, `lingoplay-games-v1`)
    en.json        برای هر زبان دیگر یک فایل (one file per target language)
```

- فایل `<lang>.json` اول در «حافظه» بارگذاری می‌شود و پیش از مترجم/AI استفاده می‌شود.
- پوشهٔ کاربر در `%APPDATA%\<app>\games\<id>\` بر پوشهٔ همراه برنامه مقدم است: می‌توان بعداً
  بستهٔ ترجمه یا کاور را جدا دانلود و همان‌جا گذاشت.

- The `<lang>.json` pack is loaded into the translation memory first, before any translator/AI.
- The player's own folder in `%APPDATA%\<app>\games\<id>\` wins over the one shipped with the app:
  a translation pack or a cover can later be downloaded there.

`meta.json` the library reads:

```json
{
  "name": "GTA VI",
  "genre": "ماجراجویی اکشن",
  "theme": "miami",
  "cover": "cover.jpg",
  "languages": ["fa"]
}
```

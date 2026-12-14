# پوشهٔ بازی‌ها · The games folder

هر بازی یک پوشه است؛ افزودن بازی تازه یعنی افزودن یک پوشه — نه تغییر کد.

Each game is one folder: adding a game is adding a folder, not changing code.

Put each declarative OCR profile in `games/<game_id>/profiles/<profile_id>.json`.
List the IDs in `game.json` under `supported_profiles` and select `default_profile`.
Run `node lingoplay-translations/tools/validate-game-package.mjs "lingoplay-translations/games/Grand Theft Auto VI"`
from the repository root. Include the returned `artifacts` array in each language's
signed catalog entry, using the final authorized download URLs. The signed translation
is downloaded in the same operation and installed at `games/<game_id>/translations/<lang>.json`.
Profile files are shared across languages. No script is downloaded.

```
games/
  Grand Theft Auto VI/  (signed game_id: gta6)
    meta.json      نام، ژانر، تم و نام فایل کاور (name, genre, theme, cover)
    cover.jpg      کاور بازی (اختیاری؛ jpg/png/webp/svg — optional)
    fa.json        ترجمهٔ بررسی‌شده برای فارسی (reviewed lines, `lingoplay-games-v1`)
    en.json        برای هر زبان دیگر یک فایل (one file per target language)
```

- فایل `<lang>.json` اول در «حافظه» بارگذاری می‌شود و پیش از مترجم/AI استفاده می‌شود.
- نصب‌کننده فقط مشخصات و کاور بازی را دارد. ترجمه با انتخاب کاربر در مرکز بسته‌ها نصب می‌شود
  و فقط از `%APPDATA%\com.lingoplay.ai\games\<id>\` یا زیرپوشهٔ `translations` خوانده می‌شود.

- The `<lang>.json` pack is loaded into the translation memory first, before any translator/AI.
- Only game metadata and art ship with the app. Translations are opt-in and loaded only from
  `%APPDATA%\com.lingoplay.ai\games\<id>\` or its `translations` subfolder.

`meta.json` the library reads:

```json
{
  "name": "Grand Theft Auto VI",
  "genre": "ماجراجویی اکشن",
  "theme": "miami",
  "cover": "cover.jpg",
  "languages": ["fa"]
}
```

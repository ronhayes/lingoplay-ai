# Bundled Persian fonts

Every font file in this folder is redistributed under the SIL Open Font License 1.1
(OFL-1.1), which permits bundling and redistribution with the application. The full
license text that ships with each family is next to it:

| File | Family | License | Upstream |
| --- | --- | --- | --- |
| `Vazirmatn.ttf` | Vazirmatn | `Vazirmatn-OFL.txt` | https://github.com/rastikerdar/vazirmatn |
| `Shabnam.ttf`, `Shabnam-Bold.ttf` | Shabnam | `Shabnam-OFL.txt` (glyph data from Roboto under Apache-2.0) | https://github.com/rastikerdar/shabnam-font |
| `MarkaziText.ttf` | Markazi Text | `MarkaziText-OFL.txt` | https://github.com/BornaIz/markazitext |
| `Gulzar-Regular.ttf` | Gulzar | `Gulzar-OFL.txt` | https://github.com/simoncozens/Gulzar |

Notes:

- The OFL allows the fonts to be used, studied, modified and redistributed freely as
  long as they are not sold by themselves and derivative fonts keep the same license.
- `ui/fonts.css` declares the `@font-face` rules. `PERSIAN_FONTS` in `ui/app.js` lists
  the same families for the subtitle font picker, where each name and a live Persian
  sample are rendered in its own face (the preview).
- No font is downloaded at runtime; all faces above ship inside the application.
- Adding a font requires: the file, its license text, an entry here, an `@font-face`
  rule and a `PERSIAN_FONTS` entry with a sample. A font without a compatible
  redistribution license must not be added.

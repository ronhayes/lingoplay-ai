// Merge GTA VI translation sources into the app's reviewed game pack.
//
// The app loads one pack per game and language (`src-tauri/resources/games/<game>/<lang>.json`):
// rows of [English, translation] plus the game's speaker names. This tool keeps the pack's existing
// (reviewed) lines and adds every source line whose English isn't there yet — matching is done with
// the same key the engine uses (memory.rs key_of), so punctuation/case differences don't duplicate.
//
// Usage (from the repo root):
//   node tools/merge_gta_translations.mjs --dialogue "path/gta6-dialogue.json" --shared "path/gta6.json"
// Options: --pack <path> (default: the GTA VI Persian pack), --dry (report only), --backup.
import fs from "node:fs";
import path from "node:path";
import crypto from "node:crypto";

const args = process.argv.slice(2);
const opt = (name, def) => {
  const i = args.indexOf(`--${name}`);
  if (i < 0) return def;
  const v = args[i + 1];
  return v && !v.startsWith("--") ? v : true;
};
const PACK = opt("pack", "src-tauri/resources/games/gta6/fa.json");
const DIALOGUE = opt("dialogue", "");
const SHARED = opt("shared", "");
const DRY = !!opt("dry", false);
const BACKUP = !!opt("backup", false);
if (!DIALOGUE && !SHARED) {
  console.error("give --dialogue <json> and/or --shared <json>");
  process.exit(2);
}

// Mirrors core/src/memory.rs key_of(): icons {n}/⟦n⟧ become {i} in order; words lower-cased;
// only letters, numbers and apostrophes kept; joined by spaces.
function keyOf(line) {
  const toks = String(line).replace(/⟦([0-9]+)⟧/g, " {i$1} ").trim().split(/\s+/);
  const out = [];
  let icon = 0;
  for (const tok of toks) {
    if (!tok) continue;
    const braced = tok.length > 2 && tok.startsWith("{") && tok.endsWith("}") && /^[0-9]+$/.test(tok.slice(1, -1));
    if (braced || /^\{i[0-9]+\}$/.test(tok)) { icon++; out.push(`{${icon}}`); continue; }
    const w = [...tok.toLowerCase()].filter((c) => /[\p{L}\p{N}']/u.test(c)).join("");
    if (w) out.push(w);
  }
  return out.join(" ");
}
const readJson = (p) => JSON.parse(fs.readFileSync(p, "utf8"));
const stats = (label, j) => {
  const rows = j.rows || [];
  console.log(`${label}: ${rows.length} rows, ${Object.keys(j.names || {}).length} names`);
};

console.log(`pack: ${PACK}`);
const pack = readJson(PACK);
stats("pack before", pack);
const rows = Array.isArray(pack.rows) ? pack.rows.slice() : [];
const names = { ...(pack.names || {}) };
const keys = new Set(rows.map(([en]) => keyOf(en)));
const keyTr = new Map();
for (const [en, tr] of rows) { const k = keyOf(en); if (!keyTr.has(k)) keyTr.set(k, tr); }
const nameKeys = new Set(Object.keys(names).map(keyOf));
const added = { dialogue: 0, shared: 0 };
const differ = [];
const sources = [];
if (DIALOGUE) sources.push(["dialogue", DIALOGUE]);
if (SHARED) sources.push(["shared", SHARED]);
for (const [which, file] of sources) {
  const src = readJson(file);
  stats(`${which} ${file}`, src);
  for (const [en, tr] of src.rows || []) {
    const en2 = String(en ?? "").trim(), tr2 = String(tr ?? "").trim();
    if (!en2 || !tr2) continue;
    const k = keyOf(en2);
    if (!k) continue;
    if (keys.has(k)) {
      // (report only: the pack's reviewed line stays)
      if (!nameKeys.has(k) && which === "dialogue" && differ.length < 5) {
        const old = keyTr.get(k);
        if (old && old.trim() !== tr2) differ.push([en2, old, tr2]);
      }
      continue;
    }
    keys.add(k);
    rows.push([en2, tr2]);
    added[which]++;
  }
  for (const [n, tr] of Object.entries(src.names || {})) {
    const k = keyOf(n);
    if (k && !nameKeys.has(k) && !keys.has(k)) { names[n] = tr; nameKeys.add(k); }
  }
}
console.log(`added: ${added.dialogue} dialogue, ${added.shared} shared`);
if (differ.length) {
  console.log("examples of existing lines whose source translation differs (kept the pack's):");
  for (const [en, old, neu] of differ) console.log(`  ${en}\n    pack: ${old}\n    sent: ${neu}`);
}
const out = {
  format: "lingoplay-games-v1",
  game: pack.game || "gta6",
  lang: pack.lang || "fa",
  count: rows.length,
  names,
  rows,
};
const text = JSON.stringify(out);
console.log(`pack after: ${rows.length} rows, ${Object.keys(names).length} names, ${(text.length / 1048576).toFixed(1)} MB`);
if (DRY) { console.log("dry run: not written"); process.exit(0); }
if (BACKUP) fs.copyFileSync(PACK, `${PACK}.bak`);
fs.writeFileSync(PACK, text);
const sha = crypto.createHash("sha256").update(fs.readFileSync(PACK)).digest("hex");
console.log(`wrote ${PACK}`);
console.log(`sha256=${sha} size=${fs.statSync(PACK).size}`);

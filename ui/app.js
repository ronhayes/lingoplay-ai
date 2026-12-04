// LingoPlay AI — SOVEREIGN interface.
// All descriptive text is Persian. Brand names, game titles, API/model names and keyboard keys
// keep their own spelling so they stay readable inside a right-to-left page.
const tauri = window.__TAURI__ || {};
const { invoke } = tauri.core || {};
const { listen } = tauri.event || {};

// Accept "#id", a bare "id", or a CSS selector (older code used all three).
const $ = (sel) => {
  if (typeof sel !== "string") return null;
  if (/^#[A-Za-z0-9_-]+$/.test(sel)) return document.getElementById(sel.slice(1));
  if (/^[A-Za-z0-9_-]+$/.test(sel)) return document.getElementById(sel);
  return document.querySelector(sel);
};
const $$ = (sel) => [...document.querySelectorAll(sel)];

// i18n.js exposes window.I18N; older builds called it window.i18n.
const I18N = window.I18N || window.i18n;
const t = (s, vars) => {
  let out = String(s ?? "");
  try { out = I18N ? I18N.t(out) : out; } catch { /* keep the original */ }
  if (vars) for (const [k, v] of Object.entries(vars)) out = out.split(`{${k}}`).join(String(v));
  return out;
};

const esc = (s) => window.AS?.esc?.(s) ?? String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);
const clone = (v) => JSON.parse(JSON.stringify(v ?? null));
const num = (v, d) => (Number.isFinite(Number(v)) ? Number(v) : d);
const toFaDigits = (v) => String(v).replace(/[0-9]/g, (d) => "۰۱۲۳۴۵۶۷۸۹"[Number(d)]);
const readImage = (file, cb) => {
  if (!file) return;
  const r = new FileReader();
  r.onload = () => cb(String(r.result || ""));
  r.readAsDataURL(file);
};

let cfg = null;
let frameSize = { w: 0, h: 0 };
let shown = { w: 0, h: 0 };
let currentTab = "source";
let previewOn = true;
let pullRun = 0;
let streaming = "";
let pullActive = false;
let previewUrl = "";
let frameStatus = "";
let snapBusy = false;
let lastSnap = null;
let saveTimer = null;
const lastSegs = {};
const lastLineH = {};
const lastTextBox = {};
const lastGameBox = {};
const lastSeen = {};

const AREA_DEFAULT = {
  id: "area", name: "ناحیه", enabled: true, x: 0.1, y: 0.1, w: 0.3, h: 0.1,
  placement: "above", font_scale: 1, match_size: true, centered_only: false, needs_box: false,
  font_family: "", text_pos: "", background: "", out_x: 0.1, out_y: 0.6, out_w: 0.8,
  out_h: 0.15, out_valign: "bottom", out_halign: "center", style: null
};
const STYLE_DEFAULT = {
  font_family: "Vazirmatn", font_size: 26, bold: true, text_color: "#ffffff", bg_color: "#000000",
  bg_opacity: 0.65, outline_color: "#000000", outline_width: 0, shadow: true, padding: 10,
  radius: 10, line_height: 1.5, keep_colors: true
};
const PROFILE_OPTS_DEFAULT = {
  fade_ms: 0, cover_min: false, cover_early: false, stack_up: false, ride: false,
  accent: false, reviewed_only: false, title_font: "", text_font: "", capture_fps: 12,
  preview_fps: 60, interval_ms: 120, stable_ms: 200, clear_after_ms: 3000,
  more: {}, pages: {}
};
const CONFIG_DEFAULT = {
  window_title: "", source_crop: null, overlay_window: "", overlay_crop: null, virtual_camera: false,
  engine: "local", target_lang: "fa", ui_lang: "fa", update_check: true, lan_page: false,
  lan_port: 8790, deepl_key: "", azure_key: "", azure_region: "", google_key: "", libre_url: "",
  libre_key: "", claude_key: "", claude_base_url: "", claude_model: "", openai_key: "",
  openai_base_url: "", openai_model: "", ollama_url: "http://localhost:11434/v1", ollama_model: "qwen2.5:7b",
  interval_ms: 120, stable_ms: 200, clear_after_ms: 3000, overlays_enabled: true, phone_text: true,
  live_translations: true, fps_badge: false, fps_corner: "top-right", capture_fps: 12,
  preview_fps: 60, preview_width: 0, image_brightness: 0, image_contrast: 0, image_saturation: 100,
  image_sharpness: 0, image_matrix: "auto", image_range: "auto", obs_port: 4455, obs_password: "",
  obs_page_port: 8790, snap_service: "", snap_style: "blur", snap_save: true, snap_lan: true,
  lan_control: false, profile: "gta6_farsisaz", profiles: [], builtins: [], areas: [],
  style: {}, profile_opts: {}, fx_view: {}, active_ai_context: "", active_glossary: []
};

const ENGINES = [
  { id: "local", name: "محلی (OPUS / NLLB)", note: "رایگان، روی همین رایانه" },
  { id: "deepl", name: "DeepL", note: "کیفیت بالا، کلید API" },
  { id: "azure", name: "Azure", note: "ترجمهٔ ابری مایکروسافت" },
  { id: "google", name: "Google", note: "ترجمهٔ ابری گوگل" },
  { id: "libre", name: "LibreTranslate", note: "سرور دلخواه" },
  { id: "claude", name: "Claude", note: "سازگار با API کلود" },
  { id: "openai", name: "OpenAI", note: "سازگار با API OpenAI" },
  { id: "ollama", name: "Ollama / LM Studio", note: "هوش مصنوعی محلی" }
];
const ENGINE_FIELDS = {
  deepl: [["deepl_key", "کلید DeepL", "password"]],
  azure: [["azure_key", "کلید Azure", "password"], ["azure_region", "منطقه", "text"]],
  google: [["google_key", "کلید Google", "password"]],
  libre: [["libre_url", "آدرس سرور", "text"], ["libre_key", "کلید (اختیاری)", "password"]],
  claude: [["claude_key", "کلید Claude", "password"], ["claude_base_url", "آدرس API", "text"], ["claude_model", "مدل", "text"]],
  openai: [["openai_key", "کلید OpenAI", "password"], ["openai_base_url", "آدرس API", "text"], ["openai_model", "مدل", "text"]],
  ollama: [["ollama_url", "آدرس سرور محلی", "text"], ["ollama_model", "مدل محلی", "text"]]
};
// Persian-only output: the game's English is always translated into Persian.
const LANGS = [
  ["fa", "فارسی"]
];
// Persian faces bundled in fonts.css, offered for the translated text on screen.
// `name` is the label (Persian); `family` is the CSS @font-face name; `sample` is the preview line.
const PERSIAN_FONTS = [
  { family: "Vazirmatn", name: "وزیرمتن", sample: "سلام! این یک متن نمونه است." },
  { family: "Shabnam", name: "شبنم", sample: "سلام! این یک متن نمونه است." },
  { family: "Markazi Text", name: "مرکزی", sample: "سلام! این یک متن نمونه است." },
  { family: "Gulzar", name: "گلزار", sample: "سلام! این یک متن نمونه است." }
];
// The FPS badge's looks (theme.css: .fps-badge[data-style="…"]).
const FPS_STYLES = [
  ["neon", "نئون"], ["glass", "شیشه‌ای"], ["terminal", "ترمینال"], ["rainbow", "رنگین‌کمان"], ["minimal", "ساده"]
];
// LingoPlay ships with one game: GTA VI. New games arrive in later app updates; the library is
// versioned so a player's older saved list (the first build listed six games) is replaced once.
const LIBRARY_VERSION = "gta6-1";
const GAME_DEFAULTS = [
  { id: "gta6", name: "Grand Theft Auto VI", aliases: "gta gta6 gtavi جی تی ای جیتیای", genre: "ماجراجویی اکشن", steam: 0, theme: "miami", translated: false }
];

const PLACEHOLDER_COVER = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='400' height='225' viewBox='0 0 400 225'%3E%3Crect fill='%2314161d' width='400' height='225'/%3E%3Ctext x='50%25' y='50%25' dominant-baseline='middle' text-anchor='middle' fill='%236b7280' font-family='sans-serif' font-size='16'%3Eبدون عکس%3C/text%3E%3C/svg%3E";
// The same empty card without its caption: on the hero the caption would float next to the title.
const PLACEHOLDER_PLAIN = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='400' height='225' viewBox='0 0 400 225'%3E%3Crect fill='%2314161d' width='400' height='225'/%3E%3C/svg%3E";

let games = [];
let selectedGameId = null;
let sortMode = "default";
let favFilter = false;
let libraryMode = "games";

// ---------------------------------------------------------------- config ----------------------------------------------------------------

function migrate(c) {
  c = c || {};
  for (const [k, v] of Object.entries(CONFIG_DEFAULT)) if (c[k] === undefined) c[k] = clone(v);
  c.profiles = Array.isArray(c.profiles) ? c.profiles : [];
  c.builtins = Array.isArray(c.builtins) ? c.builtins : [];
  c.areas = Array.isArray(c.areas) ? c.areas.map((a) => ({ ...AREA_DEFAULT, ...a })) : [];
  if (!c.areas.length) c.areas.push({ ...AREA_DEFAULT, id: "subtitle", name: "زیرنویس" });
  c.style = { ...STYLE_DEFAULT, ...(c.style || {}) };
  c.profile_opts = { ...PROFILE_OPTS_DEFAULT, ...(c.profile_opts || {}) };
  c.profile_opts.more = c.profile_opts.more || {};
  c.fx_view = c.fx_view || {};
  c.active_glossary = Array.isArray(c.active_glossary) ? c.active_glossary : [];
  return c;
}

function save(redraw = true) {
  if (!cfg) return;
  syncProfile();
  if (redraw) drawLayer();
  updateGlance();
  clearTimeout(saveTimer);
  saveTimer = setTimeout(async () => {
    saveTimer = null;
    try { await invoke("save_config", { config: cfg }); }
    catch (e) { log({ error: String(e) }); }
  }, 150);
}
window.addEventListener("pagehide", () => {
  if (saveTimer) { clearTimeout(saveTimer); saveTimer = null; invoke("save_config", { config: cfg }).catch(() => {}); }
});

const allProfiles = () => [...(cfg?.builtins || []), ...(cfg?.profiles || [])];
function activeProfile() { return allProfiles().find((p) => p.id === cfg?.profile) || (cfg?.builtins || [])[0] || null; }
const isBuiltin = (p) => (cfg?.builtins || []).some((b) => b.id === p?.id);

function syncProfile() {
  if (!cfg) return;
  const p = activeProfile();
  if (!p) return;
  p.areas = clone(cfg.areas);
  p.style = clone(cfg.style);
  p.pages = clone(cfg.profile_opts);
  p.timing = { interval_ms: cfg.interval_ms, stable_ms: cfg.stable_ms, clear_after_ms: cfg.clear_after_ms };
  p.fx = clone(cfg.fx_view);
}

function useProfile(id) {
  syncProfile();
  const p = allProfiles().find((x) => x.id === id);
  if (!p) return;
  cfg.profile = p.id;
  cfg.areas = clone(p.areas?.length ? p.areas : [{ ...AREA_DEFAULT }]);
  cfg.style = { ...STYLE_DEFAULT, ...(p.style || {}) };
  cfg.profile_opts = { ...PROFILE_OPTS_DEFAULT, ...(p.pages || {}) };
  if (p.timing) {
    cfg.interval_ms = p.timing.interval_ms ?? cfg.interval_ms;
    cfg.stable_ms = p.timing.stable_ms ?? cfg.stable_ms;
    cfg.clear_after_ms = p.timing.clear_after_ms ?? cfg.clear_after_ms;
  }
  if (p.tone) cfg.persian_style = p.tone;
  if (p.ai_context) cfg.active_ai_context = p.ai_context;
  if (p.glossary) cfg.active_glossary = clone(p.glossary);
  if (window.AS?.setLang) window.AS.setLang(cfg.target_lang || "fa");
  renderAll();
  save();
}

// ---------------------------------------------------------------- helpers ----------------------------------------------------------------

function icon(n) {
  const icons = {
    grid: '<rect x="3" y="3" width="7" height="7" rx="1.5"/><rect x="14" y="3" width="7" height="7" rx="1.5"/><rect x="3" y="14" width="7" height="7" rx="1.5"/><rect x="14" y="14" width="7" height="7" rx="1.5"/>',
    list: '<path d="M8 6h13M8 12h13M8 18h13"/><circle cx="4" cy="6" r="1"/><circle cx="4" cy="12" r="1"/><circle cx="4" cy="18" r="1"/>',
    play: '<path d="m8 5 12 7-12 7z"/>', sliders: '<path d="M4 7h16M4 17h16"/><circle cx="9" cy="7" r="3" fill="#14161a"/><circle cx="15" cy="17" r="3" fill="#14161a"/>',
    plug: '<path d="M9 3v5m6-5v5M7 8h10v4a5 5 0 01-10 0zm5 9v4"/>',
    sparkles: '<path d="m12 2 2.5 7.5L22 12l-7.5 2.5L12 22l-2.5-7.5L2 12l7.5-2.5zM5 2v4M3 4h4"/>',
    subtitles: '<rect x="3" y="5" width="18" height="14" rx="2"/><path d="M6 13h4m4 0h4M6 16h7m3 0h2"/>',
    layers: '<path d="m12 3 10 5-10 5L2 8zm-10 9 10 5 10-5m-20 4 10 5 10-5"/>',
    chevron: '<path d="m15 6-6 6 6 6"/>', plus: '<path d="M12 5v14M5 12h14"/>',
    search: '<circle cx="10.5" cy="10.5" r="6.5"/><path d="m16 16 4 4"/>',
    gamepad: '<path d="M7 7h10c2 0 3 2 4 6l1 4c.5 3-2 4-4 2l-3-3H9l-3 3c-2 2-4.5 1-4-2l1-4c1-4 2-6 4-6zM7 10v6m-3-3h6m6-2h.01m3 3h.01"/>',
    globe: '<circle cx="12" cy="12" r="9"/><ellipse cx="12" cy="12" rx="4" ry="9"/><path d="M3 12h18"/>',
    activity: '<path d="M2 12h5l3-7 4 14 3-7h5"/>',
    eye: '<path d="M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12z"/><circle cx="12" cy="12" r="3"/>',
    monitor: '<rect x="3" y="4" width="18" height="13" rx="2"/><path d="M12 17v4m-4 0h8"/>',
    camera: '<path d="M4 7h4l2-3h4l2 3h4a2 2 0 012 2v10H2V9a2 2 0 012-2z"/><circle cx="12" cy="13" r="4"/>',
    image: '<rect x="3" y="4" width="18" height="16" rx="2"/><circle cx="8.5" cy="9.5" r="1.5"/><path d="m3 17 5-5 4 4 3-3 6 6"/>',
    maximize: '<path d="M8 3H3v5m13-5h5v5M3 16v5h5m13-5v5h-5"/>',
    refresh: '<path d="M20 11a8 8 0 0 0-14.7-4.4M4 5v4h4"/><path d="M4 13a8 8 0 0 0 14.7 4.4M20 19v-4h-4"/>',
    help: '<circle cx="12" cy="12" r="9"/><path d="M9.5 9a2.5 2.5 0 1 1 3.6 2.2c-.7.4-1.1 1-1.1 1.8v.5"/><circle cx="12" cy="17" r="1"/>',
    github: '<path d="M12 2a10 10 0 0 0-3.2 19.5c.5.1.7-.2.7-.5v-1.8c-2.8.6-3.4-1.3-3.4-1.3-.5-1.2-1.1-1.5-1.1-1.5-.9-.6.1-.6.1-.6 1 .1 1.5 1 1.5 1 .9 1.5 2.3 1.1 2.9.8.1-.6.3-1.1.6-1.3-2.2-.3-4.6-1.1-4.6-5 0-1.1.4-2 1-2.7-.1-.3-.4-1.3.1-2.7 0 0 .8-.3 2.7 1a9.3 9.3 0 0 1 5 0c1.9-1.3 2.7-1 2.7-1 .5 1.4.2 2.4.1 2.7.6.7 1 1.6 1 2.7 0 3.9-2.4 4.7-4.6 5 .3.3.7.9.7 1.9v2.8c0 .3.2.6.7.5A10 10 0 0 0 12 2z"/>',
    download: '<path d="M12 3v12m0 0 4-4m-4 4-4-4"/><path d="M4 17v2a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-2"/>',
    check: '<path d="m5 12 4 4L19 6"/>', close: '<path d="M6 6l12 12M18 6 6 18"/>', trash: '<path d="M4 7h16M10 11v6M14 11v6M6 7l1 12a2 2 0 0 0 2 2h6a2 2 0 0 0 2-2l1-12M9 7V4h6v3"/>'
  };
  return `<svg class="ico" viewBox="0 0 24 24" aria-hidden="true">${icons[n] || icons.grid}</svg>`;
}
function hydrate(root = document) {
  root.querySelectorAll("[data-icon]").forEach((e) => { if (!e.querySelector("svg")) e.insertAdjacentHTML("afterbegin", icon(e.dataset.icon)); });
}
function toast(msg) {
  const el = $("#toast");
  if (!el) return;
  el.textContent = String(msg ?? "");
  el.classList.add("show");
  clearTimeout(el._timer);
  el._timer = setTimeout(() => el.classList.remove("show"), 3200);
}
function log(e) {
  console.log(e);
  if (e?.error) toast("خطا: " + e.error);
  else if (e?.info) toast(String(e.info));
}
function field(label, inner, help, extra = "") {
  return `<div class="field ${extra}"><label>${label}</label>${inner}${help ? `<div class="muted small">${help}</div>` : ""}</div>`;
}
const range = (id, value, min, max, step, label, help) =>
  field(label, `<div class="row"><input type="range" id="${id}" min="${min}" max="${max}" step="${step}" value="${value}"><span class="val" id="${id}-val">${value}</span></div>`, help);
const optionsHtml = (options, value) => options.map(([v, txt]) => `<option value="${esc(v)}" ${String(v) === String(value) ? "selected" : ""}>${esc(txt)}</option>`).join("");
const select = (id, options, value) => `<select id="${id}">${optionsHtml(options, value)}</select>`;

// Track already-bound elements to prevent duplicate listeners when tabs re-open
const boundEls = new WeakMap();
const bindOnce = (el, event, fn) => {
  if (!el) return;
  const handlers = boundEls.get(el) || new Set();
  if (handlers.has(event)) return;
  handlers.add(event);
  boundEls.set(el, handlers);
  el.addEventListener(event, fn);
};
// Clear tracking for dynamically recreated DOM sections
const clearBound = (root) => {
  if (!root) return;
  root.querySelectorAll("*").forEach((el) => boundEls.delete(el));
  boundEls.delete(root);
};

// ---------------------------------------------------------------- views ----------------------------------------------------------------

function setView(view) {
  if (view !== "play") {
    document.documentElement.classList.remove("focus-view");
    $("#focusMode")?.classList.remove("on");
  }
  $$(".view").forEach((v) => v.classList.toggle("active", v.id === view));
  $$(".nav[data-view]").forEach((b) => b.classList.toggle("active", b.dataset.view === view));
  $("#crumb").textContent = {
    library: "کتابخانه بازی‌ها", play: "استودیوی ترجمه", settings: "مرکز تنظیمات"
  }[view] || view;
  document.body.dataset.view = view;
  // (the preview stream keeps running in the settings view too, so the Image tab shows a live picture)
  if (previewOn) startPreview(); else pausePreview();
  if (view === "play") updateGlance();
  if (view === "library") renderLibrary();
  if (view === "settings") renderSettingsNav();
}

function renderLibrary() {
  let stored = [];
  try {
    stored = JSON.parse(localStorage.getItem("lingo.games") || "[]");
  } catch { stored = []; }
  stored = stored.map((g) => ({ translated: false, ...g }));
  // Older builds shipped six games. This build has GTA VI only: replace that saved list once, and
  // keep any list the player builds from here on (new games arrive in later updates).
  const stale = !stored.length || !stored.some((g) => g.id === "gta6") || localStorage.getItem("lingo.libraryVersion") !== LIBRARY_VERSION;
  if (stale) {
    games = clone(GAME_DEFAULTS);
    selectedGameId = games[0].id;
    localStorage.setItem("lingo.libraryVersion", LIBRARY_VERSION);
    saveGames();
    saveSelection();
  } else {
    games = stored;
    selectedGameId = localStorage.getItem("lingo.selected") || games[0].id;
  }
  sortMode = localStorage.getItem("lingo.sort") || "default";
  favFilter = localStorage.getItem("lingo.favFilter") === "true";
  $("#sortGames").value = sortMode;
  $("#favFilter").classList.toggle("active", favFilter);
  $("#favFilter").setAttribute("aria-pressed", String(favFilter));
  renderHero(); renderCards(); updateCounts();
}

const saveGames = () => localStorage.setItem("lingo.games", JSON.stringify(games));
const saveSelection = () => localStorage.setItem("lingo.selected", selectedGameId);

function gameImage(g) {
  if (g.cover && String(g.cover).startsWith("blob:")) return g.cover;
  if (g.localCover) return g.localCover;
  if (g.cover && String(g.cover).startsWith("data:image/")) return g.cover;
  if (g.steam) return `https://cdn.akamai.steamstatic.com/steam/apps/${g.steam}/header.jpg`;
  return PLACEHOLDER_COVER;
}
// Each game's own folder holds its card: `meta.json` (name, genre, theme, cover) and a cover
// picture. A new game is a folder there — shipped in `resources/games`, or added in the data dir —
// not an entry in this file.
async function loadGameAssets() {
  let assets = [];
  try { assets = await invoke("game_assets"); } catch { return; }
  if (!Array.isArray(assets) || !assets.length) return;
  let added = false;
  for (const a of assets) {
    if (!a || !a.id) continue;
    const meta = a.meta && typeof a.meta === "object" ? a.meta : {};
    let g = games.find((x) => x.id === a.id);
    if (!g && meta.name) {
      g = { id: a.id, name: meta.name, genre: meta.genre || "بازی", steam: 0, translated: false };
      games.push(g);
      added = true;
    }
    if (!g) continue;
    if (meta.name) g.name = meta.name;
    if (meta.genre) g.genre = meta.genre;
    if (meta.theme) g.theme = meta.theme;
    g.cover = a.cover || null;
    delete g.localCover;
  }
  saveGames();
  if (added) updateCounts();
  renderHero(); renderCards();
}
// A cover the player picked is kept with the game on disk (not only in the webview's storage).
function persistCover(id, data) {
  try {
    const p = invoke("save_game_cover", { id, data });
    if (p && p.catch) p.catch(() => {});
  } catch {}
}
function renderHero() {
  const g = games.find((x) => x.id === selectedGameId) || games[0];
  if (!g) return;
  $("#heroNumber").textContent = String(games.indexOf(g) + 1).padStart(2, "0");
  $("#heroTotal").textContent = String(games.length).padStart(2, "0");
  $("#heroTitle").textContent = g.name;
  $("#heroGenre").textContent = g.genre || "بازی";
  const img = $("#heroImage");
  img.alt = g.name;
  $("#heroFallback").style.display = "none";
  img.style.display = "";
  img.onerror = () => { img.style.display = "none"; $("#heroFallback").style.display = "flex"; };
  img.onload = () => { img.style.display = ""; $("#heroFallback").style.display = "none"; };
  const src = gameImage(g);
  img.src = src === PLACEHOLDER_COVER ? PLACEHOLDER_PLAIN : src;
  $("#playingName").textContent = g.name;
}
function renderCards() {
  let list = [...games];
  const query = ($("#search")?.value || "").trim().toLowerCase();
  if (query) list = list.filter((g) => `${g.name} ${g.aliases || ""}`.toLowerCase().includes(query));
  if (favFilter) list = list.filter((g) => g.fav);
  if (sortMode === "name") list.sort((a, b) => a.name.localeCompare(b.name));
  else if (sortMode === "fav") list.sort((a, b) => Number(!!b.fav) - Number(!!a.fav));
  else list.sort((a, b) => Number(!!b.translated) - Number(!!a.translated) || a.name.localeCompare(b.name));
  $("#cards").innerHTML = list.map((g) => {
    // Offline translation pack for this game (Persian first), when the catalog lists one.
    const pack = packRows.find((p) => p.game === g.id && p.lang === "fa") || packRows.find((p) => p.game === g.id) || null;
    const key = pack ? packKey(pack.game, pack.lang) : "";
    const busy = !!pack && packBusy.has(key);
    const prog = busy ? packProgress[key] : null;
    const pct = prog && prog.total > 0 ? Math.max(0, Math.min(100, (prog.done / prog.total) * 100)) : 0;
    const status = pack ? packStatusText(pack) : "";
    const action = pack ? packActionLabel(pack) : "";
    const size = pack ? fmtBytes(pack.size || pack.local_size) : "";
    const installed = !!(pack && pack.installed && pack.up_to_date);
    const ready = !!(pack && (pack.installed || pack.bundled));
    const canRemove = !!(pack && pack.installed);
    const busyLabel = prog ? t("در حال دانلود...") : t("در حال حذف...");
    const packHtml = !pack ? "" : `
        <div class="cardpack" data-pack="${esc(key)}">
          <button class="cardpackbtn" type="button" data-game="${esc(pack.game)}" data-lang="${esc(pack.lang)}" ${busy || installed || pack.bundled ? "disabled" : ""}>${busy ? busyLabel : t(action)}</button>
          ${busy
            ? prog
              ? `<div class="pack-progress"><div class="pack-progress-bar" style="width:${pct.toFixed(1)}%"></div></div><div class="muted small">${fmtBytes(prog.done || 0)} / ${fmtBytes(prog.total || pack.size || 0)}</div>`
              : `<div class="muted small">${busyLabel}</div>`
            : `<div class="muted small">${esc(status)}${size !== "—" ? ` · ${esc(size)}` : ""}</div>`}
          ${canRemove && !busy ? `<button class="cardpackrm" type="button" data-game="${esc(pack.game)}" data-lang="${esc(pack.lang)}">${t("حذف")}</button>` : ""}
        </div>`;
    return `
    <article class="gamecard ${g.id === selectedGameId ? "selected" : ""}" data-id="${esc(g.id)}">
      <div class="cover">
        <img class="photo" src="${esc(gameImage(g))}" alt="">
        <span class="favmark ${g.fav ? "on" : ""}" data-fav title="${t("علاقه‌مندی")}">${g.fav ? "♥" : "♡"}</span>
        <span class="cardtag translated">ترجمهٔ آنلاین و آفلاین</span>
        <span class="cardflag">${esc(g.genre || "بازی")}</span>
        <span class="cardnum">${String(games.indexOf(g) + 1).padStart(2, "0")}</span>
      </div>
      <div class="cardbody">
        <div class="cardtitle">${esc(g.name)}</div>
        <div class="carddesc"><span>${esc(g.genre || "")}</span><span class="en">${g.id === selectedGameId ? "• فعال" : ""}</span></div>
        <div class="cardactions">
          <button class="cardplay" type="button" ${ready ? "" : "disabled"} title="${ready ? "" : "اول ترجمهٔ بازی را دانلود کنید"}">${icon("play")} ${t("بازی")}</button>
        </div>
        ${packHtml}
      </div>
    </article>`;
  }).join("");
  $$("#cards .gamecard").forEach((card) => {
    card.addEventListener("click", (e) => {
      if (e.target.closest(".favmark, .cardplay, .cardpack")) return;
      selectGame(card.dataset.id);
    });
    card.querySelector(".favmark")?.addEventListener("click", (e) => { e.stopPropagation(); toggleFav(card.dataset.id); });
    card.querySelector(".cardplay")?.addEventListener("click", (e) => {
      e.stopPropagation();
      selectGame(card.dataset.id);
      setView("play");
    });
    card.querySelectorAll(".cardpackbtn").forEach((b) => b.addEventListener("click", (e) => { e.stopPropagation(); downloadPack(b.dataset.game, b.dataset.lang); }));
    card.querySelectorAll(".cardpackrm").forEach((b) => b.addEventListener("click", (e) => { e.stopPropagation(); removePack(b.dataset.game, b.dataset.lang); }));
  });
}
function selectGame(id) {
  selectedGameId = id; saveSelection(); renderHero();
  $$("#cards .gamecard").forEach((c) => c.classList.toggle("selected", c.dataset.id === id));
  updateGlance();
  loadGamePacksFor(id);
}
function toggleFav(id) {
  const g = games.find((x) => x.id === id);
  if (g) { g.fav = !g.fav; saveGames(); renderCards(); }
}
function updateCounts() { $("#count").textContent = String(games.length).padStart(2, "0"); }

// ---------------------------------------------------------------- settings navigation ----------------------------------------------------------------

const SETTING_TABS = [
  ["source", "plug", "منبع تصویر", "گرفتار تصویر"],
  ["image", "sliders", "تصویر", "گرفتار تصویر"],
  ["timing", "activity", "زمانبندی", "گرفتار تصویر"],
  ["obs", "monitor", "اتصال OBS", "گرفتار تصویر"],
  ["translator", "sparkles", "موتور ترجمه", "ترجمه"],
  ["subtitle", "subtitles", "زیرنویس", "ترجمه"],
  ["show", "layers", "نمایش و شبکه", "ترجمه"],
  ["snapshot", "camera", "اسنپشات", "ترجمه"],
  ["support", "help", "پشتیبانی", "نصب"],
  ["update", "refresh", "بروزرسانی", "نصب"]
];
const TAB_TARGETS = { ai: "translator", subtitles: "subtitle", source: "source" };

function renderSettingsNav() {
  const nav = $("#settingsnav");
  let html = "", group = "";
  SETTING_TABS.forEach(([id, ic, label, grp], i) => {
    if (grp !== group) {
      group = grp;
      html += `<div class="settings-group"><span>${esc(grp)}</span></div>`;
    }
    html += `<button data-tab="${id}" class="${id === currentTab ? "active" : ""}">${icon(ic)} ${esc(label)}</button>`;
    void i;
  });
  nav.innerHTML = html;
  $$("#settingsnav button[data-tab]").forEach((b) => b.addEventListener("click", () => openSettingTab(b.dataset.tab)));
  openSettingTab(currentTab);
}
function openSettingTab(tabId) {
  const id = TAB_TARGETS[tabId] || tabId;
  if (!SETTING_TABS.some((x) => x[0] === id)) return;
  currentTab = id;
  $$("#settingsnav button[data-tab]").forEach((b) => b.classList.toggle("active", b.dataset.tab === id));
  $$(".nav.extra[data-setting]").forEach((b) => b.classList.toggle("active", (TAB_TARGETS[b.dataset.setting] || b.dataset.setting) === id));
  renderSettingBody(id);
}
function renderSettingBody(id) {
  const tab = SETTING_TABS.find((x) => x[0] === id);
  const body = $("#settingsbody");
  if (!tab || !body) return;
  body.innerHTML = `<div class="settings-head"><div class="micro">${esc(tab[3])}</div><h2>${esc(tab[2])}</h2></div><div id="setting-${id}"></div>`;
  const root = $(`#setting-${id}`);
  ({
    source: renderSource, image: renderImage, timing: renderTiming, obs: renderObs,
    translator: renderTranslator, subtitle: renderSubtitle, show: renderShow,
    snapshot: renderSnapshot, support: renderSupport,
    update: renderUpdate
  })[id]?.(root);
}

// ---------------------------------------------------------------- source tab ----------------------------------------------------------------

async function loadWindows() {
  const sel = $("#window_title");
  if (!sel) return;
  const old = sel.value;
  sel.innerHTML = `<option value="">در جستجوی منابع...</option>`;
  try {
    const r = await invoke("list_sources");
    const r2 = r || {};
    sel.innerHTML = "";
    // The backend takes a prefixed id for everything that isn't a window title: "device:<name>",
    // "obs:<source>", "screen:<id>". Without it a capture card was looked up as a window title and
    // never opened (the picture stayed empty).
    const addGroup = (label, items) => {
      if (!items?.length) return;
      const g = document.createElement("optgroup");
      g.label = label;
      for (const it of items) {
        if (!it || !it.value) continue;
        const o = document.createElement("option");
        o.value = it.value; o.textContent = it.label; o.dir = "ltr"; g.appendChild(o);
      }
      if (g.children.length) sel.appendChild(g);
    };
    addGroup("پنجره‌های باز", (r2.windows || []).map((w) => ({ value: w.title, label: w.title })));
    addGroup("کارت کپچر / وب‌کم", (r2.devices || []).map((n) => ({ value: `device:${n}`, label: n })));
    addGroup("منابع OBS", (r2.obs?.sources || []).map((s) => ({ value: `obs:${s.name}`, label: s.name })));
    addGroup("صفحه‌نمایش", (r2.screens || []).map((s) => ({
      value: `screen:${s.id}`,
      label: `${s.name ? `${s.name} · ` : ""}#${toFaDigits(s.number || 0)} · ${toFaDigits(s.w || 0)}×${toFaDigits(s.h || 0)}`,
    })));
    if (r2.ps5) addGroup("پلی‌استیشن ۵", [{ value: r2.ps5, label: "PS5 Remote Play (در برنامه)" }]);
    if (r2.xbox) addGroup("اکس‌باکس", [{ value: r2.xbox, label: "Xbox (در برنامه)" }]);
    if (old && ![...sel.options].some((o) => o.value === old)) sel.add(new Option(old, old));
    sel.value = cfg.window_title || old || "";
    const status = $("#source-status");
    if (status && !status.textContent.trim()) status.textContent = t("منبع را انتخاب کنید تا پیشنمایش زنده آغاز شود.");
  } catch (e) {
    sel.innerHTML = `<option value="${esc(old)}">${esc(old || "منبعی یافت نشد")}</option>`;
    const status = $("#source-status");
    if (status) status.textContent = String(e);
  }
}

async function loadSoundInputs() {
  const sel = $("#card_sound_input");
  if (!sel) return;
  try {
    const r = await invoke("sound_inputs");
    const inputs = r?.inputs || [];
    sel.innerHTML = `<option value="">پیش‌فرض سیستم</option>` + inputs.map((n) => `<option value="${esc(n)}">${esc(n)}</option>`).join("");
    sel.value = cfg.card_sound_input || "";
  } catch { /* the list is only for choosing an output */ }
}

function renderSource(root) {
  root.innerHTML = `
    <h3>${t("منبع تصویر")}</h3>
    <p class="muted">${t("پنجره، کارت کپچر، صفحه‌نمایش یا Xbox/PS5 را انتخاب کنید.")}</p>
    <div class="row"><select id="window_title" class="grow"></select><button id="refresh-windows" class="btn icon" data-icon="refresh" title="${t("بازخوانی فهرست")}"></button></div>
    <div id="source-capture-info" class="muted small" style="margin-top:4px">—</div>
    <div id="source-part" class="part-row ${cfg.source_crop ? "" : "hidden"}"><div class="grow"><b>${t("بخشی از پنجره")}</b><span id="source-part-state" class="muted small"> ${cfg.source_crop ? t("انتخاب شده") : t("همهٔ پنجره")}</span></div><button id="source-part-choose" class="btn">${t("انتخاب ناحیه")}</button><button id="source-part-clear" class="link">${t("همهٔ پنجره")}</button></div>
    <div id="source-status" class="callout"></div>
    <h3>${t("آزمایش منبع زنده")}</h3>
    <p class="muted small">${t("با این جعبه مطمئن شوید منبع انتخابشده تصویر میفرستد.")}</p>
    <div class="source-test-box"><img id="source-test-frame" alt=""><div id="source-test-empty" class="muted small">${t("هنوز تصویری دریافت نشده است.")}</div></div>
    <h3>${t("صدای کارت کپچر")}</h3>
    <div class="form">
      ${switchRow("card_sound", "پخش صدای کپچر روی اسپیکر", cfg.card_sound)}
      ${field("خروجی صدا", `<select id="card_sound_input"><option value="">پیش‌فرض سیستم</option></select>`, "کارت کپچر یا میکروفونی که صدای بازی از آن می‌آید.")}
      ${range("card_sound_volume", num(cfg.card_sound_volume, 100), 0, 100, 5, "صدای کپچر")}
    </div>
    `;
  hydrate(root);
  loadWindows();
  bindOnce($("#window_title"), "change", (e) => { cfg.window_title = e.target.value; save(false); });
  bindOnce($("#refresh-windows"), "click", loadWindows);
  bindOnce($("#source-part-choose"), "click", () => {
    const v = window.prompt(t("درصدهای چپ، بالا، عرض و ارتفاع را با کاما وارد کنید، مثلاً ۱۰,۲۰,۸۰,۶۰"), "10,20,80,60");
    if (!v) return;
    const n = v.split(/[،,]/).map((x) => num(x.trim().replace(/[۰-۹]/g, (d) => "0123456789"["۰۱۲۳۴۵۶۷۸۹".indexOf(d)]), NaN));
    if (n.length !== 4 || n.some((x) => !Number.isFinite(x))) { toast(t("ورودی معتبر نیست.")); return; }
    cfg.source_crop = n.map((x) => Math.min(1, Math.max(0, x / 100)));
    $("#source-part").classList.remove("hidden");
    $("#source-part-state").textContent = " " + t("انتخاب شده");
    save(false);
  });
  bindOnce($("#source-part-clear"), "click", () => {
    cfg.source_crop = null; $("#source-part").classList.add("hidden"); save(false);
  });
  bindOnce($("#card_sound"), "change", (e) => { cfg.card_sound = e.target.checked; save(false); });
  const soundSel = $("#card_sound_input");
  if (soundSel) soundSel.addEventListener("change", (e) => { cfg.card_sound_input = e.target.value; save(false); });
  bindOnce($("#card_sound_volume"), "input", (e) => { cfg.card_sound_volume = Number(e.target.value); $("#card_sound_volume-val").textContent = e.target.value; save(false); });
  loadSoundInputs();
}

// ---------------------------------------------------------------- image tab ----------------------------------------------------------------

function renderImage(root) {
  root.innerHTML = `
    <h3>${t("کیفیت تصویر")}</h3>
    <p class="muted">${t("تنظیمات کیفیت پیشنمایش. خواندن متن همیشه از تصویر کامل و دستنخورده انجام میشود.")}</p>
    <div class="form" id="image-form">${imageFormHtml()}</div>`;
  bindImageForm();
}
function imageFormHtml() {
  const c = cfg;
  return `
    ${field("اندازهٔ پیشنمایش", select("preview_width", [
      [0, "خودکار (بهترین کیفیت پایدار)"], [3840, "۴K — ۳۸۴۰×۲۱۶۰"], [2560, "۲K — ۲۵۶۰×۱۴۴۰"],
      [1920, "۱۰۸۰p"], [1280, "۷۲۰p"]
    ], cfg.preview_auto ? 0 : c.preview_width), "کاهش اندازه فقط پیشنمایش را سبکتر میکند؛ خواندن متن همیشه از تصویر کامل است.")}
    ${cfg.preview_auto ? `<div class="row" style="margin-top:6px"><button id="autoPreview" class="btn" type="button">تنظیم خودکار مجدد</button><span class="muted small">بالاترین کیفیت و فریمی که سیستم پایدار نگه می‌دارد.</span></div>` : ""}
    ${range("image_brightness", num(c.image_brightness, 0), -100, 100, 1, "روشنایی", "تصویر را تیره یا روشن میکند.")}
    ${range("image_contrast", num(c.image_contrast, 0), -100, 100, 1, "کنتراست", "تاریکیها را عمیق و روشنیها را روشنتر میکند.")}
    ${range("image_saturation", num(c.image_saturation, 100), 0, 200, 5, "اشباع رنگ", "۱۰۰ حالت اصلی و صفر سیاهوسفید است.")}
    ${range("image_sharpness", num(c.image_sharpness, 0), 0, 100, 5, "تیزی لبهها", "مقدار بالا هاله ایجاد میکند و از پردازنده بیشتر میگیرد.")}
    ${field("نرخ فریم پیشنمایش", select("preview_fps", [...new Set([30, 60, 120, 144, 180, 200, 240, num(c.preview_fps, 60)])].sort((a, b) => a - b).map((v) => [v, `${toFaDigits(v)} فریم بر ثانیه`]), c.preview_fps), "فقط پیشنمایش این پنجره را تغییر میدهد؛ خواندن متن تحت تأثیر نیست.")}
    ${field("استاندارد رنگ", select("image_matrix", [["auto", "خودکار"], ["709", "BT.709"], ["601", "BT.601"]], c.image_matrix), "اگر رنگها سبز یا صورتی شدند، استاندارد را عوض کنید.")}
    ${field("محدودهٔ رنگ", select("image_range", [["auto", "خودکار"], ["limited", "محدود (۱۶–۲۳۵)"], ["full", "کامل (۰–۲۵۵)"]], c.image_range), "تصویر خاکستری و کم رنگ معمولاً یعنی باید «کامل» انتخاب شود.")}
    <h3>${t("نمایش نرخ فریم (FPS)")}</h3>
    <div class="form">
      ${switchRow("fps_badge", "نمایش FPS روی تصویر", cfg.fps_badge)}
      <div class="fps-samples" style="display:grid;grid-template-columns:repeat(auto-fit,minmax(96px,1fr));gap:8px;padding:10px;background:#0b0d12;border:1px solid #2a2d38;border-radius:12px">
        ${FPS_STYLES.map(([v, label]) => `<button type="button" class="fps-pick" data-pick="${v}" style="background:#0b0d12;border:1px solid ${v === (cfg.fps_style || "neon") ? "#c9b38a" : "#2a2d38"};border-radius:10px;padding:10px 8px;cursor:pointer;display:flex;flex-direction:column;align-items:center;gap:6px"><span class="fps-badge" data-style="${v}" style="position:static;display:inline-block">۶۰ FPS</span><span style="font-size:10px;color:#9aa0ab">${esc(label)}</span></button>`).join("")}
      </div>
    </div>
    <h3>${t("پیش‌نمایش تصویر")}</h3>
    <div style="position:relative;background:#000;border:1px solid #2a2d38;border-radius:10px;overflow:hidden;aspect-ratio:16/9;max-height:320px">
      <img id="imgPreview" alt="" style="width:100%;height:100%;object-fit:contain;display:block">
      <span id="imgPreviewFps" style="position:absolute;top:8px;left:8px;background:#000a;color:#3ef0d8;padding:3px 8px;border-radius:6px;font-size:11px;font-variant-numeric:tabular-nums">۰ FPS</span>
    </div>
    <div class="row" style="margin-top:8px"><button id="imgPreviewRefresh" class="btn" type="button">${t("به‌روزرسانی پیش‌نمایش")}</button></div>
    <button id="reset-image" class="btn">${t("بازنشانی تنظیمات تصویر")}</button>`;
}
function bindImageForm() {
  const bindSelect = (id, key, cast = String) => bindOnce($(`#${id}`), "change", (e) => { cfg[key] = cast(e.target.value); save(false); });
  bindOnce($("#preview_width"), "change", (e) => {
    const v = Number(e.target.value);
    cfg.preview_auto = v === 0;
    cfg.preview_width = v;
    save(false);
    if (v === 0) runAutoPreview();
  });
  bindOnce($("#autoPreview"), "click", runAutoPreview);
  bindSelect("preview_fps", "preview_fps", Number);
  bindSelect("image_matrix", "image_matrix");
  bindSelect("image_range", "image_range");
  bindOnce($("#fps_badge"), "change", (e) => { cfg.fps_badge = e.target.checked; save(false); paintFps(); syncToggleButtons(); });
  $$(".fps-samples .fps-pick").forEach((btn) => bindOnce(btn, "click", () => {
    cfg.fps_style = btn.dataset.pick;
    $$(".fps-samples .fps-pick").forEach((b) => { b.style.borderColor = b === btn ? "#c9b38a" : "#2a2d38"; });
    save(false); paintFps();
  }));
  for (const k of ["image_brightness", "image_contrast", "image_saturation", "image_sharpness"]) {
    bindOnce($(`#${k}`), "input", (e) => { cfg[k] = Number(e.target.value); $(`#${k}-val`).textContent = e.target.value; applyImageFilters(); save(false); });
  }
  bindOnce($("#imgPreviewRefresh"), "click", refreshImagePreview);
  refreshImagePreview();
  // a live preview of the picture in this tab (the stream keeps running in the background)
  clearInterval(imgPreviewTimer);
  imgPreviewTimer = setInterval(() => {
    if (!$("#imgPreview")) { clearInterval(imgPreviewTimer); imgPreviewTimer = 0; return; }
    refreshImagePreview();
  }, 1000);
  bindOnce($("#reset-image"), "click", () => {
    Object.assign(cfg, { preview_width: 0, preview_fps: 60, image_brightness: 0, image_contrast: 0, image_saturation: 100, image_sharpness: 0, image_matrix: "auto", image_range: "auto" });
    $("#image-form").innerHTML = imageFormHtml(); bindImageForm(); save(false);
  });
}
// The picture's look, as CSS filters, for the JPEG preview path and the Image tab's own preview
// (a capture card's YUY2 is filtered on the GPU by the shader in pullPreview instead).
let imgPreviewTimer = 0;
// Automatic preview: try 4K → 2K → 1080p → 720p and keep the first that stays smooth (50+ fps),
// so the app runs at the highest quality and frame rate this machine actually holds.
async function runAutoPreview() {
  if (!frameSize.w || !previewOn) { toast(t("اول یک منبع تصویر انتخاب کنید.")); return; }
  const steps = [[3840, "۴K"], [2560, "۲K"], [1920, "۱۰۸۰p"], [1280, "۷۲۰p"]];
  let chosen = steps[steps.length - 1];
  toast(t("تنظیم خودکار: در حال آزمایش سیستم…"));
  for (const [w, label] of steps) {
    cfg.preview_auto = true; cfg.preview_width = w; cfg.preview_fps = 60;
    try { await invoke("save_config", { config: cfg }); } catch { /* keep going */ }
    await new Promise((r) => setTimeout(r, 4500));
    chosen = [w, label];
    if (fpsValue >= 45) break;
  }
  cfg.preview_auto = true; cfg.preview_width = chosen[0]; cfg.preview_fps = 60;
  try { await invoke("save_config", { config: cfg }); } catch { /* keep going */ }
  toast(t("حالت خودکار: {label} / ۶۰ فریم", { label: chosen[1] }));
  if ($("#setting-image")) { renderImage($("#setting-image")); }
}
function imageFilterCss() {
  const b = 100 + num(cfg.image_brightness, 0);
  const c = 100 + num(cfg.image_contrast, 0);
  const s = num(cfg.image_saturation, 100);
  let f = `brightness(${b}%) contrast(${c}%) saturate(${s}%)`;
  // an unsharp mask (feConvolveMatrix in index.html) where the browser can run it
  if (num(cfg.image_sharpness, 0) > 0) f += " url(#lpSharpen)";
  return f;
}
function applyImageFilters() {
  const f = imageFilterCss();
  const img = $("#frame");
  // (the YUY2 canvas is filtered by its shader; the JPEG <img> needs the CSS filter)
  if (img) img.style.filter = img.hidden ? "" : f;
  const pv = $("#imgPreview");
  if (pv) pv.style.filter = pv.dataset.needFilter === "1" ? f : "";
}
function refreshImagePreview() {
  const pv = $("#imgPreview");
  if (!pv) return;
  const canvas = $("#frame-gl"), img = $("#frame");
  const src = canvas && !canvas.hidden && canvas.width > 0 ? canvas : img && !img.hidden && img.src ? img : null;
  if (!src) { applyImageFilters(); return; }
  try {
    // downscale into a small copy: cheap enough to redo for a live preview
    const sw = 640, sh = Math.max(1, Math.round(sw * (src.height || 9) / (src.width || 16)));
    const small = refreshImagePreview._c || (refreshImagePreview._c = document.createElement("canvas"));
    if (small.width !== sw || small.height !== sh) { small.width = sw; small.height = sh; }
    const g = small.getContext("2d");
    g.drawImage(src, 0, 0, sw, sh);
    pv.src = small.toDataURL("image/jpeg", 0.7);
    // a YUY2 canvas already has the shader's filters; a JPEG frame does not
    pv.dataset.needFilter = src === canvas ? "0" : "1";
  } catch { /* ignore */ }
  applyImageFilters();
}

// ---------------------------------------------------------------- timing tab ----------------------------------------------------------------

function renderTiming(root) {
  root.innerHTML = `<h3>${t("زمانبندی خواندن")}</h3><p class="muted">${t("زمانهای خواندن و ترجمهٔ متن بازی.")}</p><div class="form" id="timing-form">${timingFormHtml()}</div>`;
  bindTimingForm();
}
function timingValue(k) {
  const g = activeProfile()?.timing || {};
  if (["interval_ms", "stable_ms", "clear_after_ms"].includes(k) && cfg.timing_custom !== true && Number(g[k]) > 0) return Number(g[k]);
  return num(cfg[k], CONFIG_DEFAULT[k]);
}
function timingFormHtml() {
  const rows = [
    ["capture_fps", "تصاویر خواندن متن (در ثانیه)", 1, 144, 1, "هرچه بیشتر باشد پردازنده بیشتر کار میکند؛ ۱۲ معمولاً کافی است."],
    ["interval_ms", "فاصلهٔ خواندن ناحیهها (میلیثانیه)", 16, 1000, 2, "کمتر یعنی واکنش سریعتر و مصرف بیشتر."],
    ["stable_ms", "صبر تا آرام شدن متن (میلیثانیه)", 0, 1500, 10, "جلوگیری از ترجمهٔ متن نیمهشفاف."],
    ["clear_after_ms", "پاک شدن متن انگلیسی پس از (میلیثانیه)", 50, 3000, 10, "از چشمکزدنهای کوتاه OCR چشمپوشی میکند."]
  ];
  let html = rows.map(([k, label, min, max, step, help]) => {
    const v = timingValue(k);
    return range(k, v, min, max, step, label, help);
  }).join("");
  if (activeProfile()?.timing && cfg.timing_custom === true) html += `<button id="timing-reset" class="btn">${t("بازگشت به زمانبندی پیشفرض")}</button>`;
  return html;
}
function bindTimingForm() {
  for (const [k, min, max, step] of [["capture_fps", 1, 144, 1], ["interval_ms", 16, 1000, 2], ["stable_ms", 0, 1500, 10], ["clear_after_ms", 50, 3000, 10]]) {
    bindOnce($(`#${k}`), "input", (e) => {
      if (["interval_ms", "stable_ms", "clear_after_ms"].includes(k) && cfg.timing_custom !== true) {
        for (const x of ["interval_ms", "stable_ms", "clear_after_ms"]) cfg[x] = timingValue(x);
        cfg.timing_custom = true;
      }
      cfg[k] = Math.min(max, Math.max(min, Math.round(Number(e.target.value) / step) * step));
      $(`#${k}-val`).textContent = String(cfg[k]);
      save(false);
    });
  }
  bindOnce($("#timing-reset"), "click", () => { cfg.timing_custom = false; renderTiming($("#setting-timing")); save(false); });
}

// ---------------------------------------------------------------- OBS tab ----------------------------------------------------------------

function renderObs(root) {
  root.innerHTML = `
    <h3>${t("اتصال OBS")}</h3>
    <p class="muted">${t("فقط برای پخش زنده. در OBS گزینهٔ Tools → WebSocket Server Settings → Enable WebSocket server را فعال کنید و اینجا متصل شوید.")}</p>
    <div class="row bottom">
      ${field("پورت", `<input type="number" id="obs_port" min="1" max="65535" value="${esc(cfg.obs_port)}">`)}
      ${field("رمز عبور", `<input type="password" id="obs_password" value="${esc(cfg.obs_password)}" autocomplete="off">`)}
      <button id="obs-connect" class="btn">${t("اتصال")}</button>
    </div>
    <div id="obs-status" class="callout">${t("هنوز متصل نشده است.")}</div>
    <h3>${t("منبع مرورگر OBS")}</h3>
    <p class="muted">${t("یک Browser Source بالای منبع کارت کپچر بسازید و از این آدرس و اندازهٔ بوم OBS استفاده کنید.")}</p>
    <div class="row"><input type="text" id="obs-url" class="grow" readonly dir="ltr" value="http://127.0.0.1:${esc(cfg.obs_page_port)}/obs"><button id="obs-url-copy" class="btn">${t("کپی")}</button></div>
    <div id="obs-canvas" class="canvas-size">${t("اندازهٔ بوم اعلامشده توسط OBS: نامشخص")}</div>`;
  $("#obs_port")?.addEventListener("input", (e) => { const v = num(e.target.value, 4455); cfg.obs_port = v >= 1 && v <= 65535 ? v : 4455; save(false); });
  $("#obs_password")?.addEventListener("input", (e) => { cfg.obs_password = e.target.value; save(false); });
  $("#obs_password")?.addEventListener("keydown", (e) => { if (e.key === "Enter") $("#obs-connect")?.click(); });
  $("#obs-connect")?.addEventListener("click", async () => {
    const st = $("#obs-status");
    if (st) st.textContent = t("در حال اتصال به OBS...");
    await loadWindows();
    if (st) st.textContent = t("فهرست منابع OBS بازخوانی شد. منبع موردنظر را در تب «منبع تصویر» انتخاب کنید.");
  });
  $("#obs-url-copy")?.addEventListener("click", async () => {
    const v = $("#obs-url")?.value || "";
    try { await navigator.clipboard.writeText(v); } catch { $("#obs-url")?.select(); document.execCommand("copy"); }
    const b = $("#obs-url-copy");
    if (b) { b.textContent = t("کپی شد"); setTimeout(() => { b.textContent = t("کپی"); }, 1600); }
  });
}

// ---------------------------------------------------------------- translator tab ----------------------------------------------------------------

function renderTranslator(root) {
  const c = cfg;
  root.innerHTML = `
    <div class="card ai-setup-banner" id="ai-setup-banner">
      <div class="ai-setup-icon" aria-hidden="true">✦</div>
      <div class="grow"><b>تکمیل تنظیمات سرویس ترجمه</b><p class="muted small">کلید یا آدرس سرویس انتخاب‌شده را در فیلدهای زیر وارد کنید.</p></div>
      <button id="ai-setup-jump" class="btn">${t("باز کردن فیلدها")}</button>
    </div>
    <h3>${t("زبان خروجی")}</h3>
    <p class="muted small">${t("متن انگلیسی بازی به فارسی ترجمه میشود.")}</p>
    <div class="field">${select("target-lang", LANGS, c.target_lang)}</div>
    <p class="muted small" id="lang-note"></p>
    <h3>${t("سرویس ترجمه")}</h3>
    <p>آنلاین: سرویس‌های ترجمه و هوش مصنوعی ابری. آفلاین: مدل نصب‌شده یا Ollama / LM Studio روی همین رایانه. بستهٔ فارسی بازی برای جمله‌های موجود، بدون اینترنت استفاده می‌شود.</p>
    <div id="engines" class="engines"></div>
    <div id="engine-fields"></div>
    <h3>${t("حافظهٔ ترجمه")}</h3>
    <p class="muted small">${t("هر جملهٔ ترجمهشده را به یاد میسپارد و دفعهٔ بعد بلافاصله بازمیگرداند — بدون تماس دوباره با مترجم.")}</p>
    <div class="form" id="memory-form"></div>`;
  renderLang(); renderEngines(); renderMemory(); updateAiSetupBanner();
  $("#ai-setup-jump")?.addEventListener("click", () => $("#engine-fields")?.scrollIntoView({ behavior: "smooth", block: "center" }));
}

function renderLang() {
  const sel = $("#target-lang");
  if (!sel) return;
  sel.value = cfg.target_lang || "fa";
  bindOnce(sel, "change", () => {
    cfg.target_lang = sel.value;
    if (window.AS?.setLang) window.AS.setLang(cfg.target_lang);
    for (const k of Object.keys(lastSegs)) delete lastSegs[k];
    renderEngines(); updateLangNote(); updateGlance(); save();
  });
  updateLangNote();
}
function updateLangNote() {
  const el = $("#lang-note");
  if (el) el.textContent = "";
}
function isLocalUrl(url) {
  try { const u = new URL(String(url || "")); return ["localhost", "127.0.0.1", "::1"].includes(u.hostname); } catch { return false; }
}
function engineNeedsKey(id = cfg.engine) {
  if (id === "claude") return !String(cfg.claude_key || "").trim() && !isLocalUrl(cfg.claude_base_url);
  if (id === "openai") return !String(cfg.openai_key || "").trim() && !isLocalUrl(cfg.openai_base_url);
  if (id === "deepl") return !String(cfg.deepl_key || "").trim();
  if (id === "azure") return !String(cfg.azure_key || "").trim();
  if (id === "google") return !String(cfg.google_key || "").trim();
  if (id === "libre") return !String(cfg.libre_url || "").trim();
  return false;
}
function updateAiSetupBanner() {
  const b = $("#ai-setup-banner");
  if (b) b.classList.toggle("hidden", !["claude", "openai", "deepl", "azure", "google", "libre"].includes(cfg.engine) || !engineNeedsKey());
}
function renderEngines() {
  const box = $("#engines");
  const fields = $("#engine-fields");
  if (!box || !fields) return;
  box.innerHTML = ENGINES.map((e) => `
    <label class="engine ${cfg.engine === e.id ? "active" : ""}">
      <input type="radio" name="engine" value="${e.id}" ${cfg.engine === e.id ? "checked" : ""}>
      <div><b>${esc(e.name)}</b><span class="badge">${esc(e.note)}</span></div>
    </label>`).join("");
  $$("#engines input").forEach((r) => bindOnce(r, "change", () => { cfg.engine = r.value; renderEngines(); updateGlance(); save(false); }));
  fields.innerHTML = `<div class="form">${(ENGINE_FIELDS[cfg.engine] || []).map(([key, label, type]) => `
    <div class="field"><label>${esc(label)}</label><input type="${type}" id="field-${key}" spellcheck="false" autocomplete="off" value="${esc(cfg[key] || "")}"></div>`).join("")}</div>
    <div class="test-tr-box">
      <div class="row"><input type="text" id="test-tr-in" dir="ltr" value="Hey, back off, man!" placeholder="English test line..." class="grow"><button type="button" class="btn" id="test-tr-btn">${t("آزمایش ترجمه")}</button></div>
      <div id="test-tr-out" class="test-tr-out muted small"></div>
    </div>`;
  for (const [key] of (ENGINE_FIELDS[cfg.engine] || [])) {
    bindOnce($(`#field-${key}`), "input", (e) => { cfg[key] = e.target.value.trim(); save(false); });
  }
  bindOnce($("#test-tr-btn"), "click", async () => {
    const out = $("#test-tr-out");
    const btn = $("#test-tr-btn");
    if (!out || !btn) return;
    btn.disabled = true;
    out.className = "test-tr-out muted small";
    out.textContent = t("در حال ترجمه...");
    try {
      await invoke("save_config", { config: cfg });
      const res = await invoke("test_translate", { text: $("#test-tr-in")?.value || "" });
      out.className = "test-tr-out ok";
      out.textContent = `${res?.translation ?? ""}  (${toFaDigits(res?.ms ?? 0)} میلیثانیه)`;
    } catch (e) { out.className = "test-tr-out err"; out.textContent = String(e); }
    finally { btn.disabled = false; }
  });
  updateAiSetupBanner();
}
function renderMemory() {
  const f = $("#memory-form");
  if (!f) return;
  f.innerHTML = `<div class="callout" id="mem-stats">${t("در حال خواندن وضعیت حافظه...")}</div><button id="mem-clear" class="btn danger">${t("پاک کردن حافظه")}</button>`;
  bindOnce($("#mem-clear"), "click", async () => {
    if (!window.confirm(t("همهٔ ترجمههای ذخیرهشده پاک شود؟"))) return;
    await invoke("memory_clear"); updateMemory();
  });
  updateMemory();
}
async function updateMemory() {
  const el = $("#mem-stats");
  if (!el) return;
  try {
    const m = await invoke("memory_status");
    const lines = [t("{n} جمله ذخیره شده است.", { n: m?.entries ?? 0 })];
    if (m && (m.hits + m.misses) > 0) {
      lines.push(t("این نشست: {hits} از حافظه، {misses} ترجمهٔ جدید ({rate}٪ استفادهٔ مجدد)", { hits: m.hits, misses: m.misses, rate: Math.round(100 * m.hits / (m.hits + m.misses)) }));
    } else lines.push(t("در این نشست هنوز جملهای دیده نشده است."));
    el.innerHTML = lines.map((x) => esc(x)).join("<br>");
  } catch (e) { el.textContent = String(e); }
}

// ---------------------------------------------------------------- subtitle tab ----------------------------------------------------------------

function renderSubtitle(root) {
  root.innerHTML = `
    <h3>${t("ظاهر زیرنویس")}</h3>
    <p class="muted">${t("اندازه و شفافیت جعبه را اینجا تنظیم کنید.")}</p>
    <div class="row subtitle-look">
      ${range("qb-size", num(cfg.style.font_size, 26), 10, 96, 1, "اندازهٔ متن")}
      ${range("qb-opacity", Math.round(num(cfg.style.bg_opacity, 0.65) * 100), 0, 100, 5, "شفافیت جعبه")}
    </div>
    <div class="row subtitle-look" style="grid-template-columns:1fr; gap:8px">
      <label class="muted" style="font-size:11px">${t("فونت فارسی")}</label>
      <select id="qb-font" style="width:100%">
        ${PERSIAN_FONTS.map((f) => `<option value="${f.family}" style="font-family:'${f.family}'">${esc(f.name)} — ${esc(f.family)}</option>`).join("")}
      </select>
      <div id="fontSample" style="font-size:20px;line-height:1.7;padding:10px 12px;background:#14161d;border:1px solid #2a2d38;border-radius:10px;text-align:center"></div>
      <p class="muted" style="font-size:11px;margin:0">${t("متن نمونه با فونت انتخاب‌شده تغییر می‌کند.")}</p>
    </div>
    <h3>${t("ناحیهٔ زیرنویس")}</h3>
    <p class="muted small">${t("اگر متن بازی در کادر پیش‌فرض نیست، جای آن را با درصد تنظیم کنید.")}</p>
    <div class="row" style="grid-template-columns:repeat(4,minmax(0,1fr));gap:8px">
      <label class="muted" style="font-size:11px">${t("چپ ٪")}<input type="number" id="sub-x" min="0" max="99" style="width:100%"></label>
      <label class="muted" style="font-size:11px">${t("بالا ٪")}<input type="number" id="sub-y" min="0" max="99" style="width:100%"></label>
      <label class="muted" style="font-size:11px">${t("عرض ٪")}<input type="number" id="sub-w" min="2" max="100" style="width:100%"></label>
      <label class="muted" style="font-size:11px">${t("ارتفاع ٪")}<input type="number" id="sub-h" min="2" max="100" style="width:100%"></label>
    </div>
    <div class="row"><button id="sub-apply" class="btn" type="button">${t("اعمال ناحیه")}</button><button id="sub-full" class="link" type="button">تمام صفحه</button><button id="sub-bottom" class="link" type="button">پایین صفحه</button><button id="sub-reset" class="link" type="button">${t("پیش‌فرض")}</button></div>
    <h3>${t("کلیدهای سریع")}</h3>
    <div class="form switch-grid">
      ${switchRow("overlays_enabled", "نمایش اورلی", cfg.overlays_enabled)}
      ${switchRow("cover_english", "پوشاندن متن انگلیسی", cfg.cover_english)}
      ${switchRow("live_translations", "ترجمهٔ زنده", cfg.live_translations)}
      ${switchRow("preview-on", "پیشنمایش تصویر", previewOn)}
    </div>`;
  bindOnce($("#qb-size"), "input", (e) => { cfg.style.font_size = Number(e.target.value); $("#qb-size-val").textContent = e.target.value; save(false); });
  bindOnce($("#qb-opacity"), "input", (e) => { cfg.style.bg_opacity = Number(e.target.value) / 100; $("#qb-opacity-val").textContent = e.target.value; save(false); });
  // The selected font: shown in its own face with a live Persian sample.
  const qf = $("#qb-font");
  const paintFont = () => {
    const f = PERSIAN_FONTS.find((x) => x.family === qf.value) || PERSIAN_FONTS[0];
    qf.style.fontFamily = `'${f.family}'`;
    const sample = document.getElementById("fontSample");
    if (sample) { sample.textContent = f.sample; sample.style.fontFamily = `'${f.family}'`; }
  };
  if (qf) {
    qf.value = cfg.style.font_family || "Vazirmatn";
    if (!qf.value) qf.value = "Vazirmatn";
    paintFont();
    qf.onchange = (e) => { cfg.style.font_family = e.target.value; save(); paintFont(); };
  }
  const subArea = (cfg.areas || []).find((a) => a.id === "subtitles");
  const sc = cfg.subtitles_crop || (subArea ? [subArea.x, subArea.y, subArea.w, subArea.h] : [0.1, 0.8, 0.8, 0.118]);
  const setSub = (id, v) => { const el = $("#sub-" + id); if (el) el.value = Math.round(v * 100); };
  setSub("x", sc[0]); setSub("y", sc[1]); setSub("w", sc[2]); setSub("h", sc[3]);
  $("#sub-apply")?.addEventListener("click", () => {
    const n = (id) => Math.max(0, Math.min(100, Number($("#sub-" + id)?.value) || 0));
    cfg.subtitles_crop = [n("x") / 100, n("y") / 100, Math.max(2, n("w")) / 100, Math.max(2, n("h")) / 100];
    save();
    toast(t("ناحیهٔ زیرنویس ذخیره شد."));
  });
  $("#sub-reset")?.addEventListener("click", () => { cfg.subtitles_crop = null; save(); renderSubtitle(root); });
  $("#sub-full")?.addEventListener("click", () => { cfg.subtitles_crop = [0, 0, 1, 1]; save(); toast("کل صفحه خوانده می‌شود."); renderSubtitle(root); });
  $("#sub-bottom")?.addEventListener("click", () => { cfg.subtitles_crop = [0.05, 0.6, 0.9, 0.37]; save(); toast("نیمهٔ پایین صفحه خوانده می‌شود."); renderSubtitle(root); });
  bindOnce($("#preview-on"), "change", (e) => setPreview(e.target.checked));
  bindSwitches();
}
function switchRow(id, label, on) {
  return `<label class="check"><input type="checkbox" id="${id}" ${on ? "checked" : ""}> <span>${esc(label)}</span></label>`;
}
function bindSwitches() {
  for (const id of ["overlays_enabled", "cover_english", "live_translations"]) {
    $(`#${id}`)?.addEventListener("change", (e) => { cfg[id] = e.target.checked; save(false); syncToggleButtons(); });
  }
  $("#preview-on")?.addEventListener("change", (e) => setPreview(e.target.checked));
}
function syncToggleButtons() {
  $("#overlayBtn")?.classList.toggle("on", !!cfg?.overlays_enabled);
  $("#hideBtn")?.classList.toggle("on", !!cfg?.cover_english);
  $("#fpsBtn")?.classList.toggle("on", !!cfg?.fps_badge);
  paintFps();
}

// ---------------------------------------------------------------- fps badge ----------------------------------------------------------------

// Frames counted in pullPreview(); painted once a second while the badge is on.
let fpsFrames = 0, fpsValue = 0, fpsLast = 0, fpsLive = false;
function fpsTick() {
  // Counted whether the badge is on or not, so switching it on shows the rate at once.
  const first = !fpsLive;
  fpsLive = true;
  fpsFrames++;
  const now = performance.now();
  if (!fpsLast) fpsLast = now;
  if (now - fpsLast >= 1000) {
    fpsValue = Math.round((fpsFrames * 1000) / (now - fpsLast));
    fpsFrames = 0;
    fpsLast = now;
    paintFps();
  } else if (first) {
    paintFps(); // first frame of a run: show the badge at once (0 until the first second is measured)
  }
}
function fpsStop() {
  fpsFrames = 0; fpsLast = 0; fpsValue = 0; fpsLive = false;
  paintFps();
}
function paintFps() {
  const b = $("#fpsBadge");
  if (!b) return;
  b.dataset.corner = cfg?.fps_corner || "top-right";
  b.dataset.style = cfg?.fps_style || "neon";
  const show = !!cfg?.fps_badge && fpsLive;
  b.hidden = !show;
  const label = `${toFaDigits(fpsLive ? fpsValue : 0)} FPS`;
  const pv = $("#imgPreviewFps");
  if (pv) pv.textContent = label;
  if (show) b.textContent = label;
}
  const info = $("#source-capture-info");
  if (info && frameSize.w) info.textContent = `${toFaDigits(frameSize.w)}×${toFaDigits(frameSize.h)} · ${label}`;

// ---------------------------------------------------------------- show / network tab ----------------------------------------------------------------

async function loadOverlayWindows() {
  const sel = $("#overlay_window");
  if (!sel) return;
  const old = sel.value;
  try {
    const r = await invoke("list_windows");
    const arr = Array.isArray(r) ? r : (r?.windows || []);
    sel.innerHTML = `<option value="">همین پنجره</option>` + arr.map((w) => {
      const v = typeof w === "string" ? w : (w.title || w.name || "");
      return `<option value="${esc(v)}" dir="ltr">${esc(v)}</option>`;
    }).join("");
    sel.value = cfg.overlay_window || "";
    void old;
  } catch { sel.innerHTML = `<option value="">همین پنجره</option>`; }
}
function renderShow(root) {
  root.innerHTML = `
    <h3>${t("اورلی روی این رایانه")}</h3>
    <p class="hint">${t("ترجمهها را روی پنجرهٔ بازی میکشد. فقط در تنظیمات پیشرفتهٔ کپچر یا پخش، پنجرهٔ دیگری انتخاب کنید.")}</p>
    <div class="row"><select id="overlay_window" class="grow"></select><button id="refresh-overlay-windows" class="btn icon" data-icon="refresh" title="${t("بازخوانی فهرست")}"></button></div>
    <div id="overlay-part" class="part-row ${cfg.overlay_crop ? "" : "hidden"}"><div class="grow"><b>${t("بخشی از پنجره")}</b> <span class="muted small">${cfg.overlay_crop ? t("انتخاب شده") : t("همهٔ پنجره")}</span></div><button id="overlay-part-choose" class="btn">${t("انتخاب ناحیه")}</button><button id="overlay-part-clear" class="link">${t("همهٔ پنجره")}</button></div>
    <div id="overlay-status" class="callout">${t("پیشنمایش و ترجمه به بکاند محلی نیاز دارند.")}</div>
    <h3>${t("دوربین مجازی")}</h3>
    ${switchRow("virtual_camera", "ارسال بهعنوان دوربین", cfg.virtual_camera)}
    <div id="vcam-status" class="callout">${t("پس از فعالسازی، تصویر ترجمهشده بهعنوان دوربین در دسترس است.")}</div>
    <h3>${t("تلویزیون و شبکه")}</h3>
    <p class="hint">${t("ترجمهها را روی تلویزیون یا دستگاه دیگری در شبکهٔ خانگی نشان دهید.")}</p>
    <button id="tv-find" class="btn wide">${t("جستجوی تلویزیون")}</button>
    <div id="tv-found" class="tv-list"></div><div id="tv-connected" class="tv-list"></div>
    ${switchRow("lan_page", "اشتراک در شبکهٔ خانگی", cfg.lan_page)}
    <div id="lan-info" class="callout"></div>
    ${switchRow("lan_control", "اجازهٔ تغییر از آن صفحه", cfg.lan_control)}`;
  hydrate(root);
  loadOverlayWindows(); updateTvs(); updateLan(); updateVcam();
  bindOnce($("#refresh-overlay-windows"), "click", loadOverlayWindows);
  bindOnce($("#overlay_window"), "change", (e) => { cfg.overlay_window = e.target.value; save(false); });
  bindOnce($("#overlay-part-choose"), "click", () => {
    const v = window.prompt(t("درصدهای چپ، بالا، عرض و ارتفاع را با کاما وارد کنید:"), "10,20,80,60");
    if (!v) return;
    const n = v.split(/[،,]/).map((x) => num(x.trim(), NaN));
    if (n.length !== 4 || n.some((x) => !Number.isFinite(x))) return;
    cfg.overlay_crop = n.map((x) => Math.min(1, Math.max(0, x / 100)));
    $("#overlay-part").classList.remove("hidden"); save(false);
  });
  bindOnce($("#overlay-part-clear"), "click", () => { cfg.overlay_crop = null; $("#overlay-part").classList.add("hidden"); save(false); });
  for (const id of ["virtual_camera", "lan_page", "lan_control"]) {
    bindOnce($(`#${id}`), "change", (e) => { cfg[id] = e.target.checked; save(false); if (id === "lan_page") updateLan(); if (id === "virtual_camera") updateVcam(); });
  }
  bindOnce($("#tv-find"), "click", async () => {
    const el = $("#tv-found");
    if (el) el.textContent = t("در حال جستجو...");
    await invoke("find_tvs").catch((e) => { if (el) el.textContent = String(e); });
    updateTvs();
  });
}
async function updateTvs() {
  const box = $("#tv-connected");
  if (!box) return;
  try {
    const r = await invoke("list_tvs");
    const arr = Array.isArray(r) ? r : (r?.tvs || []);
    box.innerHTML = arr.length ? arr.map((x) => `<div class="row tv-row"><span class="grow">${esc(x.name || x.address || "دستگاه")}</span><button class="link" data-remove="${esc(x.id || x.name || "")}">${t("قطع")}</button></div>`).join("") : t("دستگاه متصلی وجود ندارد.");
    $$("#tv-connected [data-remove]").forEach((b) => b.addEventListener("click", async () => { await invoke("remove_tv", { id: b.dataset.remove }); updateTvs(); }));
  } catch { box.textContent = t("فهرست دستگاهها در دسترس نیست."); }
}
async function updateLan() {
  const el = $("#lan-info");
  if (!el) return;
  if (!cfg.lan_page) { el.textContent = t("اشتراک غیرفعال است."); return; }
  try {
    const r = await invoke("lan_info");
    el.textContent = r?.url || `http://127.0.0.1:${cfg.lan_port}`;
  } catch { el.textContent = `http://127.0.0.1:${cfg.lan_port}`; }
}
async function updateVcam() {
  const el = $("#vcam-status");
  if (!el) return;
  try {
    const r = await invoke("vcam_status");
    el.textContent = cfg.virtual_camera ? (r?.status || t("دوربین مجازی فعال است.")) : t("دوربین مجازی خاموش است.");
  } catch { el.textContent = cfg.virtual_camera ? t("دوربین مجازی فعال است.") : t("دوربین مجازی خاموش است."); }
}

// ---------------------------------------------------------------- snapshot tab ----------------------------------------------------------------

function renderSnapshot(root) {
  root.innerHTML = `
    <h3>${t("اسنپشات")}</h3>
    <p class="muted">${t("همهٔ متنهای تصویر بازی را یکجا ترجمه و روی تصویر نشان میدهد؛ مانند یک عکس ترجمهشده.")}</p>
    <button id="snap-take" class="btn wide">${t("ترجمهٔ تمام تصویر")}</button>
    <div id="snap-status" class="callout hidden"></div>
    <div id="snap-last" class="snap-last"></div>
    <h3>${t("سرویس اسنپشات")}</h3>
    <div class="form" id="snap-form">${snapFormHtml()}</div>`;
  bindSnapForm();
  $("#snap-take")?.addEventListener("click", takeSnapshot);
}
function snapFormHtml() {
  const used = cfg.snap_service || cfg.engine;
  const eng = ENGINES.find((e) => e.id === used);
  const help = used === "gemini-image" ? t("مدل تصویری گوگل کل تصویر را بازمینویسد؛ ممکن است جزئیات کوچک تغییر کند.")
    : used === "azure-image" ? t("Azure تصویر را با ترجمه بازمینویسد و به endpoint و کلید مخصوص نیاز دارد.")
      : ["claude", "openai"].includes(used) ? t("تصویر و متن شناسیشده در یک درخواست به مدل فرستاده میشوند.")
        : t("هر متن جداگانه ترجمه و از حافظهٔ ترجمه استفاده میشود.");
  return `
    ${field("سرویس ترجمه", select("snap-service", [["", `${t("همان سرویس ترجمهٔ زنده")} (${eng?.name || used})`], ...ENGINES.map((e) => [e.id, e.name]), ["gemini-image", "Gemini (Nano Banana)"], ["azure-image", "ترجمهٔ تصویری Azure"]], cfg.snap_service || ""), help)}
    ${used === "azure-image" ? field("آدرس endpoint", `<input id="snap-az-ep" value="${esc(cfg.snap_azure_endpoint || "")}">`) : ""}
    ${used === "azure-image" ? field("کلید Azure", `<input type="password" id="snap-az-key" value="${esc(cfg.snap_azure_key || "")}">`) : ""}
    ${used === "gemini-image" ? field("کلید Gemini", `<input type="password" id="snap-gm-key" value="${esc(cfg.snap_gemini_key || "")}">`) : ""}
    ${field("سبک نمایش", select("snap-style", [["blur", "تصویر، تارشده"], ["solid", "رنگ یکدست"]], cfg.snap_style))}
    ${switchRow("snap_save", "ذخیرهٔ هر اسنپشات", cfg.snap_save !== false)}
    ${switchRow("snap_lan", "اجازهٔ اسنپشات از صفحهٔ خانگی", cfg.snap_lan !== false)}
    <div class="field"><label>${t("میانبر صفحهکلید")}</label><div class="row"><input id="snap-hotkey" class="grow" readonly dir="ltr" value="${esc(cfg.snap_hotkey || "")}"><button id="snap-hotkey-clear" class="link">${t("حذف")}</button></div><div class="muted small">${t("روی جعبه کلیک کنید و کلیدها را فشار دهید؛ حتی داخل بازی کار میکند.")}</div></div>
    <button id="snap-folder" class="btn">${t("باز کردن پوشهٔ اسنپشاتها")}</button>`;
}
function bindSnapForm() {
  bindOnce($("#snap-service"), "change", (e) => { cfg.snap_service = e.target.value; $("#snap-form").innerHTML = snapFormHtml(); bindSnapForm(); save(false); });
  for (const [id, key] of [["snap-az-ep", "snap_azure_endpoint"], ["snap-az-key", "snap_azure_key"], ["snap-gm-key", "snap_gemini_key"]]) {
    bindOnce($(`#${id}`), "input", (e) => { cfg[key] = e.target.value.trim(); save(false); });
  }
  bindOnce($("#snap-style"), "change", (e) => { cfg.snap_style = e.target.value; save(false); });
  for (const id of ["snap_save", "snap_lan"]) bindOnce($(`#${id}`), "change", (e) => { cfg[id] = e.target.checked; save(false); });
  bindOnce($("#snap-folder"), "click", () => invoke("open_snapshots_folder").catch(log));
  bindOnce($("#snap-hotkey-clear"), "click", async () => { cfg.snap_hotkey = ""; await invoke("set_snap_hotkey", { keys: "" }).catch(log); save(false); $("#snap-hotkey").value = ""; });
  const hk = $("#snap-hotkey");
  bindOnce(hk, "focus", () => { hk.value = t("...فشار دهید"); });
  bindOnce(hk, "blur", () => { hk.value = cfg.snap_hotkey || ""; });
  bindOnce(hk, "keydown", async (e) => {
    e.preventDefault();
    if (e.key === "Escape") { hk.blur(); return; }
    if (e.key === "Backspace" || e.key === "Delete") { hk.blur(); await invoke("set_snap_hotkey", { keys: "" }); cfg.snap_hotkey = ""; save(false); return; }
    if (["Control", "Shift", "Alt", "Meta"].includes(e.key)) return;
    const parts = [];
    if (e.ctrlKey) parts.push("Control");
    if (e.altKey) parts.push("Alt");
    if (e.shiftKey) parts.push("Shift");
    parts.push(e.key.length === 1 ? `Key${e.key.toUpperCase()}` : e.key);
    const keys = parts.join("+");
    hk.blur();
    cfg.snap_hotkey = keys;
    await invoke("set_snap_hotkey", { keys }).catch(log);
    save(false);
    hk.value = keys;
  });
}
async function takeSnapshot() {
  if (snapBusy) return;
  snapBusy = true;
  const st = $("#snap-status");
  if (st) { st.classList.remove("hidden"); st.textContent = t("در حال ترجمهٔ تصویر..."); }
  try {
    const snap = await invoke("take_snapshot");
    lastSnap = snap;
    if (st) st.textContent = t("اسنپشات آماده شد.");
    if (snap && window.Snap?.show) {
      window.Snap.show(snap, { style: cfg.snap_style || "blur", labels: { translated: "ترجمهشده", original: "اصلی", save: "ذخیره", close: "بستن", folder: "باز کردن پوشهٔ اسنپشاتها" } });
    }
  } catch (e) {
    if (st) st.textContent = `${t("خطا در ترجمهٔ تصویر:")} ${e}`;
    toast(`${t("خطا:")} ${e}`);
  } finally { snapBusy = false; }
}

// ---------------------------------------------------------------- packs (on library cards) ----------------------------------------------------------------

const packBusy = new Set();
let packProgress = {};
let packRows = [];
let packCatalogLoaded = false;

function fmtBytes(n) {
  const v = Number(n);
  if (!Number.isFinite(v) || v <= 0) return "—";
  if (v < 1024 * 1024) return `${Math.max(1, Math.round(v / 1024))} کیلوبایت`;
  return `${(v / (1024 * 1024)).toFixed(v >= 100 * 1024 * 1024 ? 0 : 1)} مگابایت`;
}

function packKey(game, lang) { return `${game}:${lang}`; }

function packStatusText(p) {
  if (p.installed && p.up_to_date) return "نصب‌شده و به‌روز";
  if (p.installed && p.bundled) return "نسخهٔ دانلودشده (به‌روزرسانی موجود)";
  if (p.installed) return "نصب‌شده";
  if (p.bundled && p.up_to_date) return "همراه برنامه";
  if (p.bundled) return "همراه برنامه (به‌روزرسانی موجود)";
  return "آمادهٔ دانلود";
}

function packActionLabel(p) {
  // A pack that ships inside the app needs no download: the button says so and stays disabled.
  if (p.bundled) return "همراه برنامه";
  if (p.installed && p.up_to_date) return "نصب‌شده";
  if (p.installed && !p.up_to_date && p.version) return "به‌روزرسانی";
  return "دانلود";
}

// Fetch the pack catalog once and keep it in memory; library cards read from `packRows`.
// The Rust side falls back to the bundled list when offline, so this usually succeeds.
async function loadPackCatalog(force = false) {
  if (packCatalogLoaded && !force) return packRows;
  try {
    const list = await invoke("pack_catalog");
    packRows = Array.isArray(list) ? list : [];
    packCatalogLoaded = true;
  } catch (e) {
    // Keep whatever we already have; cards simply keep their current labels.
    if (!packRows.length) packRows = [];
  }
  return packRows;
}

async function downloadPack(game, lang) {
  const key = packKey(game, lang);
  if (packBusy.has(key)) return;
  packBusy.add(key);
  packProgress[key] = { done: 0, total: 0 };
  renderCards();
  try {
    await invoke("download_game_pack", { game, lang });
    toast(t("بستهٔ ترجمه نصب شد."));
  } catch (e) {
    toast(`${t("دانلود بسته ناموفق بود:")} ${e}`);
  } finally {
    packBusy.delete(key);
    delete packProgress[key];
    await loadPackCatalog(true).catch(() => {});
    renderCards();
  }
}

async function removePack(game, lang) {
  const key = packKey(game, lang);
  if (packBusy.has(key)) return;
  if (!window.confirm(t("بستهٔ دانلودشده از این رایانه حذف شود؟ نسخهٔ همراه برنامه، اگر وجود داشته باشد، دوباره استفاده می‌شود."))) return;
  packBusy.add(key);
  renderCards();
  try {
    await invoke("remove_game_pack", { game, lang });
    toast(t("بستهٔ دانلودشده حذف شد."));
  } catch (e) {
    toast(`${t("حذف بسته ناموفق بود:")} ${e}`);
  } finally {
    packBusy.delete(key);
    await loadPackCatalog(true).catch(() => {});
    renderCards();
  }
}

async function loadGamePacksFor(id) {
  if (!id) return;
  try { await invoke("load_game_packs", { game: id }); } catch { /* pack loading is optional */ }
}

// ---------------------------------------------------------------- update tab ----------------------------------------------------------------

// ---------------------------------------------------------------- support tab ----------------------------------------------------------------

function renderSupport(root) {
  const base = "https://github.com/ronhayes/lingoplay-ai";
  root.innerHTML = `
    <h3>${t("پشتیبانی و گزارش باگ")}</h3>
    <p class="muted">${t("اگر به مشکلی برخوردید یا پیشنهادی دارید، از این بخش به ما اطلاع دهید.")}</p>
    <div class="form">
      <div class="field"><label>${t("مخزن رسمی")}</label><div class="row"><span class="en muted small" style="flex:1;overflow:hidden;text-overflow:ellipsis">${base}</span><button class="btn" id="sup-repo">${t("باز کردن")}</button></div></div>
      <div class="field"><label>${t("گزارش باگ")}</label><div class="row"><button class="btn" id="sup-bug">${t("ثبت باگ در GitHub")}</button><button class="btn" id="sup-issues">${t("مشکلات باز")}</button></div></div>
      <div class="field"><label>${t("نسخه‌ها")}</label><div class="row"><button class="btn" id="sup-releases">${t("صفحهٔ انتشارها")}</button></div></div>
      <div class="field"><label>${t("نسخهٔ برنامه")}</label><span id="sup-version" class="muted small">…</span></div>
      <div class="row"><button class="btn" id="sup-copy">${t("کپی اطلاعات برای گزارش")}</button></div>
      <div id="sup-info" class="callout hidden small"></div>
    </div>`;
  const link = (id, url) => $("#" + id)?.addEventListener("click", () => invoke("open_project_link", { url }).catch((e) => toast(String(e))));
  link("sup-repo", base);
  link("sup-bug", base + "/issues/new?labels=bug");
  link("sup-issues", base + "/issues");
  link("sup-releases", base + "/releases");
  invoke("app_version").then((v) => { const el = $("#sup-version"); if (el) el.textContent = v; }).catch(() => {});
  $("#sup-copy")?.addEventListener("click", async () => {
    const v = await invoke("app_version").catch(() => "?");
    const text = `LingoPlay AI ${v}\nEngine: ${cfg?.engine || "?"}\nSource: ${cfg?.window_title || "?"}\n${navigator.userAgent}`;
    try { await navigator.clipboard.writeText(text); toast(t("اطلاعات برای گزارش کپی شد.")); }
    catch { const el = $("#sup-info"); if (el) { el.classList.remove("hidden"); el.textContent = text; } }
  });
}

async function renderUpdate(root) {
  root.innerHTML = `
    <h3>${t("بروزرسانی برنامه")}</h3>
    <p class="muted">${t("نسخه‌های جدید از مخزن رسمی LingoPlay AI نصب می‌شوند. اگر نسخهٔ جدید مشکل داشت، می‌توانید به نسخهٔ قبلی برگردید.")}</p>
    <div class="form" id="update-form">
      <div class="field"><label>${t("نسخه فعلی")}</label><span id="update-current" class="muted small">—</span></div>
      <div class="field"><label>${t("نسخه در دسترس")}</label><span id="update-available" class="muted small">—</span></div>
      <div class="row"><button id="update-check" class="btn">${t("بررسی به‌روزرسانی")}</button><button id="update-install" class="btn" disabled>${t("نصب")}</button></div>
      <div class="row"><button id="update-previous" class="btn outline">${t("بازگشت به نسخهٔ قبل")}</button></div>
      <div id="update-status" class="callout hidden small"></div>
    </div>`;
  const cur = $("#update-current"), avail = $("#update-available"), st = $("#update-status");
  const btnCheck = $("#update-check"), btnInst = $("#update-install"), btnPrev = $("#update-previous");
  let updateInfo = null;
  let currentVer = "";
  try { currentVer = await invoke("app_version"); } catch {}
  if (cur) cur.textContent = currentVer || t("ناشناخته");
  const say = (text, bad = false) => { st.classList.remove("hidden"); st.textContent = text; st.style.color = bad ? "#ff8a8a" : ""; };
  const check = async () => {
    st.classList.add("hidden"); btnInst.disabled = true; avail.textContent = "—";
    say(t("در حال بررسی…"));
    try {
      const u = await invoke("check_update");
      updateInfo = u || null;
      if (u && u.version) {
        avail.textContent = u.version;
        say(t("نسخهٔ {version} در دسترس است.", { version: u.version }));
        btnInst.disabled = false;
      } else {
        avail.textContent = t("نسخهٔ جدیدی نیست");
        say(t("برنامه به‌روز است."));
      }
    } catch (e) { say(`${t("خطا در بررسی:")} ${e}`, true); }
  };
  btnCheck?.addEventListener("click", check);
  btnInst?.addEventListener("click", async () => {
    if (!updateInfo) return;
    say(t("در حال دانلود و نصب به‌روزرسانی…"));
    btnInst.disabled = true;
    try {
      await invoke("install_update");
      say(t("نصب شد. برنامه دوباره راه‌اندازی می‌شود…"));
      await new Promise((r) => setTimeout(r, 1500));
      location.reload();
    } catch (e) { say(`${t("نصب ناموفق بود:")} ${e}`, true); btnInst.disabled = false; }
  });
  btnPrev?.addEventListener("click", async () => {
    if (!confirm(t("به نسخهٔ قبلی برگردیم؟ برنامه بسته و نسخهٔ قبلی نصب می‌شود."))) return;
    say(t("در حال دانلود نسخهٔ قبلی…"));
    btnPrev.disabled = true;
    try {
      await invoke("install_previous");
      say(t("نسخهٔ قبلی نصب شد. برنامه دوباره راه‌اندازی می‌شود…"));
      await new Promise((r) => setTimeout(r, 1500));
      location.reload();
    } catch (e) { say(`${t("نصب نسخهٔ قبلی ناموفق بود:")} ${e}`, true); btnPrev.disabled = false; }
  });
  check();
}

function exportProfiles() {
  const data = JSON.stringify({ profiles: cfg.profiles, builtins: cfg.builtins }, null, 2);
  const url = URL.createObjectURL(new Blob([data], { type: "application/json" }));
  const a = document.createElement("a");
  a.href = url; a.download = "lingoplay-profiles.json"; a.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}
function pickProfilesFile() {
  const input = document.createElement("input");
  input.type = "file";
  input.accept = "application/json,.json";
  input.onchange = (e) => importProfiles(e.target.files?.[0]);
  input.click();
}
function importProfiles(file) {
  if (!file) return;
  const reader = new FileReader();
  reader.onload = async () => {
    try {
      const d = JSON.parse(String(reader.result));
      if (Array.isArray(d.profiles)) cfg.profiles = d.profiles;
      if (Array.isArray(d.builtins)) cfg.builtins = d.builtins;
      save();
      toast(t("پروفایلها وارد شدند."));
    } catch (e) { toast(`${t("خطا:")} ${e}`); }
  };
  reader.readAsText(file);
}
function installGtaCover() {
  const input = document.createElement("input");
  input.type = "file";
  input.accept = "image/*";
  input.onchange = (e) => {
    const file = e.target.files?.[0];
    if (!file) return;
    readImage(file, (data) => {
      const g = games.find((x) => x.id === "gta6") || games.find((x) => x.name?.toLowerCase().includes("gta"));
      if (g) { g.cover = data; g.localCover = data; persistCover(g.id, data); saveGames(); renderHero(); renderCards(); toast(t("کاور GTA VI نصب شد.")); }
      else toast(t("بازی GTA VI در کتابخانه یافت نشد."));
    });
  };
  input.click();
}

// ---------------------------------------------------------------- preview / events ----------------------------------------------------------------

function startPreview() {
  previewOn = true;
  const el = $("#preview-on");
  if (el) el.checked = true;
  const btn = $("#previewBtn");
  if (btn) btn.classList.add("on");
  if (streaming && !pullActive) pullPreview(streaming, ++pullRun);
}
function pausePreview() {
  pullRun++;
  streaming = "";
  pullActive = false;
  fpsStop(); // no frames arriving: the badge would only show a stale rate
}
function stopPreview() {
  previewOn = false;
  const el = $("#preview-on");
  if (el) el.checked = false;
  const btn = $("#previewBtn");
  if (btn) btn.classList.remove("on");
  pausePreview();
}
function setPreview(on) {
  if (on) startPreview(); else stopPreview();
  document.body.classList.toggle("no-preview", !on);
  try { localStorage.setItem("lingo.preview", on ? "on" : "off"); } catch { /* ignore */ }
}
function ensureFrameEls() {
  let img = $("#frame");
  if (!img) {
    img = document.createElement("img");
    img.id = "frame"; img.alt = "";
    $("#viewport")?.prepend(img);
  }
  let canvas = $("#frame-gl");
  if (!canvas) {
    canvas = document.createElement("canvas");
    canvas.id = "frame-gl"; canvas.hidden = true;
    $("#viewport")?.prepend(canvas);
  }
  return { img, canvas };
}
const YUV = { gl: null, prog: null, tex: null, w: 0, h: 0, u: {} };
function yuvInit() {
  const canvas = $("#frame-gl");
  if (!canvas) return false;
  const gl = canvas.getContext("webgl2", { alpha: false, antialias: false, depth: false });
  if (!gl) return false;
  const sh = (type, src) => {
    const s = gl.createShader(type);
    gl.shaderSource(s, src); gl.compileShader(s);
    if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s));
    return s;
  };
  const prog = gl.createProgram();
  gl.attachShader(prog, sh(gl.VERTEX_SHADER, `#version 300 es
    void main() { vec2 p = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2); gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0); }`));
  gl.attachShader(prog, sh(gl.FRAGMENT_SHADER, `#version 300 es
    precision highp float;
    uniform highp sampler2D tex; uniform int height;
    uniform float yOff, yScale, cScale, kr, kgu, kgv, kb, bright, contr, sat, sharp;
    out vec4 color;
    vec3 rgbAt(ivec2 p) {
      int tx = clamp(p.x >> 1, 0, textureSize(tex, 0).x - 1);
      int ty = clamp(height - 1 - p.y, 0, height - 1);
      vec4 s = texelFetch(tex, ivec2(tx, ty), 0) * 255.0;
      float y = ((p.x & 1) == 0 ? s.r : s.b);
      y = (y - yOff) * yScale;
      float u = (s.g - 128.0) * cScale, v = (s.a - 128.0) * cScale;
      return clamp(vec3(y + kr * v, y - kgu * u - kgv * v, y + kb * u) / 255.0, 0.0, 1.0);
    }
    void main() {
      ivec2 p = ivec2(gl_FragCoord.xy); vec3 rgb = rgbAt(p);
      if (sharp > 0.0) {
        vec3 blur = (rgbAt(p + ivec2(2,0)) + rgbAt(p - ivec2(2,0)) + rgbAt(p + ivec2(0,1)) + rgbAt(p - ivec2(0,1))) * 0.25;
        rgb += (rgb - blur) * sharp;
      }
      rgb = (clamp(rgb, 0.0, 1.0) - 0.5) * contr + 0.5 + bright;
      float l = dot(clamp(rgb, 0.0, 1.0), vec3(0.2126, 0.7152, 0.0722));
      rgb = mix(vec3(l), clamp(rgb, 0.0, 1.0), sat);
      color = vec4(clamp(rgb, 0.0, 1.0), 1.0);
    }`));
  gl.linkProgram(prog);
  if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(prog));
  gl.useProgram(prog);
  for (const n of ["tex", "height", "yOff", "yScale", "cScale", "kr", "kgu", "kgv", "kb", "bright", "contr", "sat", "sharp"]) YUV.u[n] = gl.getUniformLocation(prog, n);
  const tex = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, tex);
  for (const [k, v] of [[gl.TEXTURE_MIN_FILTER, gl.NEAREST], [gl.TEXTURE_MAG_FILTER, gl.NEAREST], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]]) gl.texParameteri(gl.TEXTURE_2D, k, v);
  gl.pixelStorei(gl.UNPACK_ALIGNMENT, 4);
  Object.assign(YUV, { gl, prog, tex, w: 0, h: 0 });
  return true;
}
function yuvDraw(data, w, h, bt709, fullRange) {
  // A lost WebGL context (a GPU reset, the window going fullscreen on some drivers) draws
  // nothing and can leave a blank canvas: drop it so the next frame makes a fresh one.
  if (YUV.gl && YUV.gl.isContextLost()) {
    Object.assign(YUV, { gl: null, prog: null, tex: null, w: 0, h: 0 });
  }
  if (!YUV.gl && !yuvInit()) return false;
  const gl = YUV.gl, canvas = $("#frame-gl");
  if (!gl || !canvas) return false;
  // draw at the window's size, not the source's: the shader scales the frame. A 4K source in a
  // 1400 px window then costs ~0.5 MP instead of 8 MP (the old path capped the preview at ~18 fps).
  if (YUV.w !== w || YUV.h !== h) {
    canvas.width = w; canvas.height = h; gl.viewport(0, 0, w, h);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, w / 2, h, 0, gl.RGBA, gl.UNSIGNED_BYTE, data);
    Object.assign(YUV, { w, h });
  } else gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, w / 2, h, gl.RGBA, gl.UNSIGNED_BYTE, data);
  const m709 = cfg.image_matrix === "709" ? true : cfg.image_matrix === "601" ? false : bt709;
  const full = cfg.image_range === "full" ? true : cfg.image_range === "limited" ? false : fullRange;
  const [kr, kgu, kgv, kb] = m709 ? [1.5748, 0.1873, 0.4681, 1.8556] : [1.402, 0.3441, 0.7141, 1.772];
  const u = YUV.u;
  gl.uniform1i(u.tex, 0); gl.uniform1i(u.height, h);
  gl.uniform1f(u.yOff, full ? 0 : 16); gl.uniform1f(u.yScale, full ? 1 : 255 / 219); gl.uniform1f(u.cScale, full ? 1 : 255 / 224);
  for (const [n, v] of [["kr", kr], ["kgu", kgu], ["kgv", kgv], ["kb", kb]]) gl.uniform1f(u[n], v);
  gl.uniform1f(u.bright, num(cfg.image_brightness, 0) / 200);
  gl.uniform1f(u.contr, 1 + num(cfg.image_contrast, 0) / 100);
  gl.uniform1f(u.sat, num(cfg.image_saturation, 100) / 100);
  gl.uniform1f(u.sharp, num(cfg.image_sharpness, 0) / 125);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  return true;
}
async function pullPreview(url, run) {
  const { img, canvas } = ensureFrameEls();
  let seq = 0, shownUrl = null, first = true;
  pullActive = true;
  const testImg = () => $("#source-test-frame");
  while (run === pullRun && url) {
    try {
      const r = await fetch(`${url}?after=${seq}`, { cache: "no-store" });
      if (run !== pullRun) break;
      if (r.status !== 200) { if (r.status !== 204) await new Promise((res) => setTimeout(res, 1000)); continue; }
      seq = num(r.headers.get("X-Seq"), 0);
      if (r.headers.get("Content-Type") === "application/x-yuy2") {
        const w = num(r.headers.get("X-Width"), 0), h = num(r.headers.get("X-Height"), 0);
        const data = new Uint8Array(await r.arrayBuffer());
        if (run !== pullRun) break;
        if (yuvDraw(data, w, h, r.headers.get("X-Matrix") !== "601", r.headers.get("X-Range") === "full")) {
          canvas.hidden = false; img.hidden = true;
          img.style.filter = ""; // the shader applied the look already
          fpsTick();
          try { const ti = testImg(); if (ti && ti.offsetParent !== null && (!ti.dataset.next || Date.now() > Number(ti.dataset.next))) { ti.src = canvas.toDataURL("image/jpeg", 0.72); const empty = $("#source-test-empty"); if (empty) empty.hidden = true; ti.dataset.next = String(Date.now() + 700); } } catch { /* ignore */ }
          if (first) { first = false; fitFrame(); }
        }
        continue;
      }
      const blobUrl = URL.createObjectURL(await r.blob());
      if (run !== pullRun) { URL.revokeObjectURL(blobUrl); break; }
      // one decode per frame: draw the same <img> and wait for it, instead of preloading a second
      // Image (which decoded every frame twice)
      img.hidden = false; canvas.hidden = true;
      img.style.filter = imageFilterCss();
      const loaded = new Promise((res) => { img.onload = () => res(true); img.onerror = () => res(false); });
      img.src = blobUrl;
      if (!(await loaded)) { URL.revokeObjectURL(blobUrl); continue; }
      if (run !== pullRun) { URL.revokeObjectURL(blobUrl); break; }
      const ti = testImg(); if (ti) ti.src = blobUrl;
      const empty = $("#source-test-empty"); if (empty) empty.hidden = true;
      fpsTick();
      if (shownUrl) URL.revokeObjectURL(shownUrl);
      shownUrl = blobUrl;
      if (first) { first = false; fitFrame(); }
    } catch { await new Promise((res) => setTimeout(res, 500)); }
  }
  if (run === pullRun) pullActive = false;
}
function onPreviewFrame(payload) {
  const p = payload || {};
  frameStatus = I18N?.tMsg ? I18N.tMsg(p.status || "") : (p.status || "");
  frameSize = { w: num(p.w, 0), h: num(p.h, 0) };
  const statusText = frameStatus || t("منبع متصل نیست");
  for (const id of ["captureStatus", "missionStatus", "source-status", "overlay-status"]) {
    const el = $(`#${id}`);
    if (el && id !== "source-status") el.textContent = statusText;
  }
  $("#captureDot")?.classList.toggle("off", !p.live);
  $("#captureDot")?.classList.toggle("on", !!p.live);
  $("#liveDot")?.classList.toggle("off", !p.live);
  $("#liveDot")?.classList.toggle("on", !!p.live);
  $("#empty").style.display = p.live ? "none" : "";
  if (p.live) {
    previewUrl = p.preview_url || previewUrl;
    if (previewOn) {
      if (streaming !== previewUrl) { streaming = previewUrl; pullRun++; pullActive = false; }
      if (streaming && !pullActive) pullPreview(streaming, ++pullRun);
    }
    fitFrame();
  } else {
    streaming = ""; pullRun++; pullActive = false;
    fpsStop();
    const { img, canvas } = ensureFrameEls();
    img.removeAttribute("src"); img.style.width = img.style.height = "0";
    canvas.hidden = true;
    const ti = $("#source-test-frame"); if (ti) ti.removeAttribute("src");
    const empty = $("#source-test-empty"); if (empty) empty.hidden = false;
    $("#overlayText").style.display = "none";
    shown = { w: 0, h: 0 };
  }
  void p;
}
function fitFrame() {
  const vp = $("#viewport");
  const { img, canvas } = ensureFrameEls();
  if (!vp || !frameSize.w || !frameSize.h) return;
  const rect = vp.getBoundingClientRect();
  if (!rect.width || !rect.height) return;
  const scale = Math.min(rect.width / frameSize.w, rect.height / frameSize.h);
  shown = { w: frameSize.w * scale, h: frameSize.h * scale };
  for (const el of [img, canvas]) {
    el.style.width = `${shown.w}px`; el.style.height = `${shown.h}px`;
    el.style.left = `${(rect.width - shown.w) / 2}px`; el.style.top = `${(rect.height - shown.h) / 2}px`;
  }
}
new ResizeObserver(fitFrame).observe($("#viewport") || document.body);

function onTranslation(p) {
  const ev = p || {};
  if (ev.error) { addLog({ error: ev.error, area: ev.area }); return; }
  if (ev.area) {
    lastSegs[ev.area] = ev.segments || [];
    lastLineH[ev.area] = num(ev.line_h, 0);
    if (ev.text_box) lastTextBox[ev.area] = ev.text_box;
    if (ev.game_box) lastGameBox[ev.area] = ev.game_box;
    lastSeen[ev.area] = Date.now();
  }
  addLog(ev);
  drawLayer();
}
function onCaptureStatus(p) {
  const s = typeof p === "string" ? p : (p?.status || "");
  for (const id of ["captureStatus", "missionStatus", "source-status"]) { const el = $(`#${id}`); if (el && s) el.textContent = I18N?.tMsg ? I18N.tMsg(s) : s; }
}

function addLog(data) {
  const logBox = $("#log");
  if (!logBox) return;
  const empty = logBox.querySelector(".logempty");
  if (empty) empty.remove();
  const item = document.createElement("div");
  item.className = "logitem";
  const area = (cfg?.areas || []).find((a) => a.id === data.area);
  const when = new Date(data.at || Date.now());
  const time = when.toLocaleTimeString("fa-IR", { hour: "2-digit", minute: "2-digit", second: "2-digit", hour12: false });
  if (data.error) {
    item.innerHTML = `<div class="source">${esc(time)}</div><p class="err">${esc(data.error)}</p>`;
  } else if (data.info) {
    item.innerHTML = `<div class="source">${esc(time)}</div><p>${esc(data.info)}</p>`;
  } else {
    const en = data.en_segments?.length ? window.AS.segHtml(data.en_segments) : esc(data.en || "");
    const fa = data.segments?.length ? window.AS.segHtml(data.segments) : "";
    const where = area?.name || data.area || "بازی";
    item.innerHTML = `<div class="source">${esc(time)} · ${esc(where)}</div><p class="en" dir="ltr">${en}</p><p class="fa">${fa}</p>`;
  }
  logBox.prepend(item);
  while (logBox.children.length > 120) logBox.lastElementChild.remove();
}
function sampleSegments() {
  const segs = Object.values(lastSegs).find((x) => x?.length);
  return segs || [];
}
function drawLayer() {
  const el = $("#overlayText");
  if (!el) return;
  const segs = sampleSegments();
  if (!segs.length || !cfg?.overlays_enabled || document.body?.dataset?.view !== "play") { el.style.display = "none"; return; }
  el.innerHTML = window.AS.segHtml(segs);
  // the player's font (Subtitle tab) applies to the text following the picture too
  el.style.fontFamily = `'${cfg.style?.font_family || "Vazirmatn"}', Tahoma, sans-serif`;
  el.style.display = "block";
}
function updateGlance() {
  if (!cfg) return;
  const eng = ENGINES.find((e) => e.id === cfg.engine);
  const lang = LANGS.find((l) => l[0] === cfg.target_lang);
  const source = cfg.window_title || (frameStatus || t("منبع متصل نیست"));
  const set = (id, v) => { const el = $(`#${id}`); if (el && v != null) el.textContent = v; };
  set("sourceLabel", source.length > 26 ? `${source.slice(0, 24)}…` : source);
  set("engineLabel", eng?.name || cfg.engine);
  set("langLabel", lang?.[1] || cfg.target_lang);
  set("fpsLabel", `${toFaDigits(cfg.capture_fps || 12)} فریم بر ثانیه`);
  set("missionEngine", eng?.name || cfg.engine);
  set("missionLang", lang?.[1] || cfg.target_lang);
  set("railStatusText", frameStatus || t("محیط آماده"));
  syncToggleButtons();
  const st = $("#captureStatus");
  if (st && !frameStatus) st.textContent = t("تصویر متصل نیست");
}

// ---------------------------------------------------------------- fullscreen / commands ----------------------------------------------------------------

function isFullscreen() { return document.documentElement.classList.contains("fullscreen"); }
async function setFullscreen(on) {
  if (on && document.body.dataset.view !== "play") setView("play");
  document.documentElement.classList.toggle("fullscreen", on);
  // the bottom bar stays hidden until the mouse reaches the bottom edge (see the mousemove below)
  document.querySelector(".screencontrols")?.classList.remove("show");
  if (on) fsWakeCursor();
  else { clearTimeout(fsCursorTimer); document.documentElement.classList.remove("cursor-idle"); }
  $("#full")?.setAttribute("title", on ? t("خروج از تمامصفحه") : t("تمامصفحه"));
  try { await window.__TAURI__.window.getCurrentWindow().setFullscreen(on); }
  catch (e) { log({ error: String(e) }); }
  requestAnimationFrame(fitFrame);
}
// In fullscreen: show the control bar only while the mouse is at the bottom edge, so a click there
// always lands on a button (and the rest of the picture stays clean). The pointer itself hides after
// a couple of idle seconds and comes back on any movement.
let fsCursorTimer = 0;
function fsWakeCursor() {
  document.documentElement.classList.remove("cursor-idle");
  clearTimeout(fsCursorTimer);
  fsCursorTimer = setTimeout(() => {
    if (document.documentElement.classList.contains("fullscreen")) document.documentElement.classList.add("cursor-idle");
  }, 2500);
}
document.addEventListener("mousemove", (e) => {
  if (!document.documentElement.classList.contains("fullscreen")) return;
  fsWakeCursor();
  const bar = document.querySelector(".screencontrols");
  if (!bar) return;
  bar.classList.toggle("show", e.clientY >= innerHeight - 110);
});
const COMMANDS = [
  { id: "library", label: "رفتن به کتابخانه", keys: "Alt 1", action: () => setView("library") },
  { id: "play", label: "رفتن به استودیو", keys: "Alt 2", action: () => setView("play") },
  { id: "settings", label: "رفتن به تنظیمات", keys: "Alt 3", action: () => setView("settings") },
  { id: "fullscreen", label: "تغییر تمامصفحه", keys: "F11", action: () => setFullscreen(!isFullscreen()) },
  { id: "snapshot", label: "گرفتن اسنپشات", keys: "", action: takeSnapshot },
  { id: "exportProfiles", label: "خروجی پروفایلها", keys: "", action: exportProfiles },
  { id: "importProfiles", label: "ورود پروفایلها", keys: "", action: pickProfilesFile }
];
function openCommand() {
  $("#commandDialog")?.showModal();
  renderCommands();
  $("#commandSearch")?.focus();
}
function closeCommand() { if ($("#commandDialog")?.open) $("#commandDialog").close(); }
function renderCommands() {
  const box = $("#commandResults");
  if (!box) return;
  box.innerHTML = COMMANDS.map((c) => `<button data-id="${c.id}"><span>${esc(c.label)}</span><small class="en">${esc(c.keys)}</small></button>`).join("");
  $$("#commandResults button").forEach((b) => b.addEventListener("click", () => { COMMANDS.find((c) => c.id === b.dataset.id)?.action(); closeCommand(); }));
}
function filterCommands() {
  const q = ($("#commandSearch")?.value || "").toLowerCase();
  $$("#commandResults button").forEach((b) => { b.style.display = b.textContent.toLowerCase().includes(q) ? "" : "none"; });
}

function addDemoLog() {
  const demo = [
    ["Press ⟦1⟧ to open the map.", "برای باز کردن نقشه ⟦1⟧ را فشار دهید."],
    ["Mission failed. The target escaped.", "مأموریت ناموفق بود. هدف فرار کرد."],
    ["Lucia: We're not done yet.", "لوچیا: ما هنوز تمام نکردهایم."]
  ];
  for (const [en, fa] of demo) addLog({ source: "DEMO", area: "demo", segments: [[en, null], [fa, "#e3d6bc"]] });
}
function copyLog() {
  const text = $$("#log .logitem").map((i) => i.textContent).join("\n");
  navigator.clipboard?.writeText(text)?.then(() => toast(t("کپی شد")))?.catch(() => toast(t("خطا در کپی")));
}

function renderAll() {
  if (!cfg) return;
  if ($("#setting-source")) renderSource($("#setting-source"));
  if ($("#setting-image")) renderImage($("#setting-image"));
  if ($("#setting-timing")) renderTiming($("#setting-timing"));
  if ($("#setting-obs")) renderObs($("#setting-obs"));
  if ($("#setting-translator")) renderTranslator($("#setting-translator"));
  if ($("#setting-subtitle")) renderSubtitle($("#setting-subtitle"));
  if ($("#setting-show")) renderShow($("#setting-show"));
  if ($("#setting-snapshot")) renderSnapshot($("#setting-snapshot"));
}

// ---------------------------------------------------------------- init ----------------------------------------------------------------

async function loadConfig() {
  try {
    cfg = migrate(await invoke("get_config"));
    if (window.AS?.setLang) window.AS.setLang(cfg.target_lang || "fa");
    I18N?.setLang?.(cfg.ui_lang || "fa");
    try { previewOn = localStorage.getItem("lingo.preview") !== "off"; } catch { previewOn = true; }
    $("preview-on") && ($("preview-on").checked = previewOn);
    $("#previewBtn")?.classList.toggle("on", previewOn);
    hydrate();
    renderLibrary();
    loadGameAssets();
    renderSettingsNav();
    setupEvents();
    updateGlance();
    listenEvents();
    loadGamePacksFor(selectedGameId);
    loadPackCatalog().then(() => renderCards()).catch(() => {});
  } catch (e) {
    log({ error: String(e) });
    cfg = migrate(null);
    hydrate(); renderLibrary(); renderSettingsNav(); setupEvents();
    loadPackCatalog().then(() => renderCards()).catch(() => {});
  }
}

function setupEvents() {
  // View navigation and quick setting jumps (static elements, attached once).
  $$("[data-view]").forEach((b) => b.addEventListener("click", () => {
    if (b.dataset.profile) useProfile(b.dataset.profile);
    setView(b.dataset.view);
  }));
  $$("[data-setting]").forEach((b) => b.addEventListener("click", () => {
    if (b.dataset.profile) useProfile(b.dataset.profile);
    openSettingTab(b.dataset.setting); setView("settings");
  }));
  $("#topLaunch")?.addEventListener("click", () => setView("play"));
  $("#heroLaunch")?.addEventListener("click", () => setView("play"));
  $("#uploadCover")?.addEventListener("click", () => $("#activeCoverFile")?.click());
  $("#activeCoverFile")?.addEventListener("change", (e) => {
    const file = e.target.files?.[0];
    const g = games.find((x) => x.id === selectedGameId);
    if (!file || !g) return;
    readImage(file, (data) => { g.cover = data; persistCover(g.id, data); saveGames(); renderHero(); renderCards(); toast(t("کاور ذخیره شد.")); });
  });
  $("#sortGames")?.addEventListener("change", (e) => { sortMode = e.target.value; localStorage.setItem("lingo.sort", sortMode); renderCards(); });
  $("#favFilter")?.addEventListener("click", () => { favFilter = !favFilter; localStorage.setItem("lingo.favFilter", String(favFilter)); $("#favFilter").classList.toggle("active", favFilter); $("#favFilter").setAttribute("aria-pressed", String(favFilter)); renderCards(); });
  $("#search")?.addEventListener("input", renderCards);
  $("#layoutToggle")?.addEventListener("click", () => {
    $("#cards").classList.toggle("listmode");
    $("#layoutToggle").innerHTML = icon($("#cards").classList.contains("listmode") ? "grid" : "list");
  });
  $("#previewBtn")?.addEventListener("click", () => setPreview(!previewOn));
  $("#focusMode")?.addEventListener("click", () => {
    document.documentElement.classList.toggle("focus-view");
    $("#focusMode")?.classList.toggle("on", document.documentElement.classList.contains("focus-view"));
  });
  $("#overlayBtn")?.addEventListener("click", () => { cfg.overlays_enabled = !cfg.overlays_enabled; syncToggleButtons(); save(false); });
  $("#hideBtn")?.addEventListener("click", () => { cfg.cover_english = !cfg.cover_english; syncToggleButtons(); save(false); });
  $("#fpsBtn")?.addEventListener("click", () => { cfg.fps_badge = !cfg.fps_badge; syncToggleButtons(); save(false); });
  $("#snap")?.addEventListener("click", takeSnapshot);
  $("#imgSettings")?.addEventListener("click", async () => {
    if (isFullscreen()) await setFullscreen(false);
    setView("settings");
    openSettingTab("image");
  });
  $("#full")?.addEventListener("click", () => setFullscreen(!isFullscreen()));
  $("#copyLog")?.addEventListener("click", copyLog);
  $("#clear")?.addEventListener("click", () => { $("#log").innerHTML = `<div class="logempty"><div><span data-icon="subtitles"></span>${t("ترجمههای بازی اینجا نمایش داده میشوند.")}</div></div>`; hydrate($("#log")); });
  $("#demo")?.addEventListener("click", addDemoLog);
  $("#commandOpen")?.addEventListener("click", openCommand);
  $("#closeCommand")?.addEventListener("click", closeCommand);
  $("#commandSearch")?.addEventListener("input", filterCommands);
  document.addEventListener("keydown", (e) => {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") { e.preventDefault(); openCommand(); }
    else if (e.key === "Escape") { if (isFullscreen()) setFullscreen(false); else closeCommand(); }
    else if (e.key === "F11" && !e.repeat) { e.preventDefault(); setFullscreen(!isFullscreen()); }
    else if (e.altKey && ["1", "2", "3"].includes(e.key)) { e.preventDefault(); setView(["library", "play", "settings"][Number(e.key) - 1]); }
  });
  $("#exportProfiles")?.addEventListener("click", exportProfiles);
  $("#importProfiles")?.addEventListener("click", pickProfilesFile);
  $("#installGtaCover")?.addEventListener("click", installGtaCover);
  window.toast = toast;
  window.addLog = addLog;
  hydrate();
}

function listenEvents() {
  const on = (name, fn) => listen(name, (e) => { try { fn(e.payload); } catch (err) { log({ error: String(err) }); } }).catch(log);
  on("frame", onPreviewFrame);
  on("translation", onTranslation);
  on("status-msg", (s) => { if (s) log({ info: I18N?.tMsg ? I18N.tMsg(s) : s }); });
  on("config", (c) => { cfg = migrate(c); if (window.AS?.setLang) window.AS.setLang(cfg.target_lang || "fa"); I18N?.setLang?.(cfg.ui_lang || "fa"); updateGlance(); renderSettingsNav(); });
  on("snapshot", (s) => { lastSnap = s; renderSnapshot($("#setting-snapshot") || $("#settingsbody")); });
  on("pack-progress", (p) => {
    if (!p || !p.game || !p.lang) return;
    const key = packKey(p.game, p.lang);
    packProgress[key] = { done: Number(p.done) || 0, total: Number(p.total) || 0 };
    const row = document.querySelector(`[data-pack="${CSS.escape(key)}"]`);
    if (!row) return;
    const bar = row.querySelector(".pack-progress-bar");
    const txt = row.querySelector(".pack-progress + .muted.small");
    const total = packProgress[key].total || 0;
    const done = packProgress[key].done || 0;
    const pct = total > 0 ? Math.max(0, Math.min(100, (done / total) * 100)) : 0;
    if (bar) bar.style.width = `${pct.toFixed(1)}%`;
    if (txt) txt.textContent = `${fmtBytes(done)} / ${fmtBytes(total)}`;
  });
  on("quick-hotkey", (v) => {
    const id = v === "overlays" ? "overlays_enabled" : v === "cover" ? "cover_english" : null;
    const el = id && $(`#${id}`);
    if (el) { el.checked = !el.checked; el.dispatchEvent(new Event("change")); }
  });
  on("snap-hotkey", () => takeSnapshot());
}

document.addEventListener("DOMContentLoaded", loadConfig);

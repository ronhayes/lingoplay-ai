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
let localSaveAt = 0;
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
const lastEn = {};
const lastLineH = {};
const lastPanel = {};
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
  lan_port: 8791, deepl_key: "", azure_key: "", azure_region: "", google_key: "", libre_url: "",
  libre_key: "", claude_key: "", claude_base_url: "", claude_model: "", openai_key: "",
  openai_base_url: "", openai_model: "", custom_key: "", custom_base_url: "", custom_model: "",
  ollama_url: "http://localhost:11434/v1", ollama_model: "qwen2.5:7b",
  interval_ms: 120, stable_ms: 200, clear_after_ms: 3000, overlays_enabled: true, phone_text: true,
  live_translations: true, fps_badge: false, fps_corner: "top-right", capture_fps: 12,
  preview_fps: 60, preview_width: 0, image_brightness: 0, image_contrast: 0, image_saturation: 100,
  image_sharpness: 0, image_matrix: "auto", image_range: "auto", obs_port: 4455, obs_password: "",
  obs_page_port: 8790, snap_service: "", snap_style: "blur", snap_save: true, snap_lan: true,
  lan_control: false, profile: "gta6", profiles: [], builtins: [], areas: [],
  style: {}, profile_opts: {}, fx_view: {}, active_ai_context: "", active_glossary: []
};

// Credentials the backend owns. An empty field is sent as "cleared" only when the player
// actually emptied it (cleared_keys); otherwise the backend keeps what it has, so a stale or
// redacted settings object can never erase a key. The intent logic lives in secret-intent.js so it
// can be tested without a browser.
const SECRET_KEYS = window.SecretIntent.KEYS;
const secretIntent = window.SecretIntent.create();
function rememberSecrets(c) { secretIntent.remember(c); }
function markSecret(key, value) { secretIntent.mark(key, value); }
function savePayload() { return { ...cfg, cleared_keys: secretIntent.clearedKeys(cfg) }; }
function commitSecrets(payload) { secretIntent.commit(payload, cfg); }
async function persistConfig() {
  const payload = savePayload();
  localSaveAt = Date.now();
  await invoke("save_config", { config: payload });
  commitSecrets(payload);
}

const ENGINES = [
  { id: "local", name: "محلی (OPUS / NLLB)", note: "رایگان، روی همین رایانه" },
  { id: "deepl", name: "DeepL", note: "کیفیت بالا، کلید API" },
  { id: "azure", name: "Azure", note: "ترجمهٔ ابری مایکروسافت" },
  { id: "google", name: "Google", note: "ترجمهٔ ابری گوگل" },
  { id: "libre", name: "LibreTranslate", note: "سرور دلخواه" },
  { id: "claude", name: "Claude", note: "سازگار با API کلود" },
  { id: "openai", name: "OpenAI", note: "سازگار با API OpenAI" },
  { id: "custom", name: "سرویس سفارشی", note: "هر API سازگار با OpenAI" },
  { id: "ollama", name: "Ollama / LM Studio", note: "هوش مصنوعی محلی" }
];
// Fields that are useful but not required to get going (hidden behind "advanced").
const ADVANCED_ENGINE_KEYS = new Set([
  "claude_base_url", "claude_model", "openai_base_url", "openai_model", "custom_model",
]);
const ENGINE_FIELDS = {
  deepl: [["deepl_key", "کلید DeepL", "password"]],
  azure: [["azure_key", "کلید Azure", "password"], ["azure_region", "منطقه", "text"]],
  google: [["google_key", "کلید Google", "password"]],
  libre: [["libre_url", "آدرس سرور", "text"], ["libre_key", "کلید (اختیاری)", "password"]],
  claude: [["claude_key", "کلید Claude", "password"], ["claude_base_url", "آدرس API", "text"], ["claude_model", "مدل", "text"]],
  openai: [["openai_key", "کلید OpenAI", "password"], ["openai_base_url", "آدرس API", "text"], ["openai_model", "مدل", "text"]],
  custom: [["custom_base_url", "آدرس API (الزامی)", "text"], ["custom_key", "کلید API (اختیاری)", "password"], ["custom_model", "مدل", "text"]],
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
// System fonts that really have Persian letters (from the Windows font list), loaded once.
// A player who installed their own Persian face can use it in the overlay too.
let systemFonts = [];
async function loadSystemFonts() {
  try {
    const list = await invoke("list_fonts");
    systemFonts = (Array.isArray(list) ? list : [])
      .filter((f) => f && f.name && (f.covers || []).includes("fa"))
      .map((f) => f.name);
  } catch { systemFonts = []; }
}
function fontOptions() {
  const bundled = PERSIAN_FONTS.map((f) => `<option value="${esc(f.family)}" style="font-family:'${esc(f.family)}'">${esc(f.name)} — ${esc(f.family)}</option>`).join("");
  const system = systemFonts.length
    ? `<optgroup label="فونت‌های سیستم">${systemFonts.map((n) => `<option value="${esc(n)}" style="font-family:'${esc(n)}'">${esc(n)}</option>`).join("")}</optgroup>`
    : "";
  return bundled + system;
}
// The FPS badge's looks (theme.css: .fps-badge[data-style="…"]).
const FPS_STYLES = [
  ["minimal", "مینیمال"], ["tactical", "تاکتیکال"], ["neon", "نئونی"], ["glass", "شیشه‌ای"], ["cyber", "سایبر"],
  ["race", "ریسینگ"], ["terminal", "ترمینال"], ["arcade", "آرکید"], ["rainbow", "اسپکتروم"], ["esports", "ای‌اسپورت"]
];
// LingoPlay ships with one game: Grand Theft Auto VI. New games arrive in later app updates; the library is
// versioned so a player's older saved list (the first build listed six games) is replaced once.
const LIBRARY_VERSION = "gta6-1";
const GAME_DEFAULTS = [
  { id: "gta6", name: "Grand Theft Auto VI", aliases: "gta gta6 gtavi جی تی ای جیتیای", genre: "ماجراجویی اکشن", steam: 0, theme: "miami", translated: false }
];

const PLACEHOLDER_COVER = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='400' height='225' viewBox='0 0 400 225'%3E%3Crect fill='%2314161d' width='400' height='225'/%3E%3Ctext x='50%25' y='50%25' dominant-baseline='middle' text-anchor='middle' fill='%236b7280' font-family='sans-serif' font-size='16'%3Eبدون عکس%3C/text%3E%3C/svg%3E";
// The same empty card without its caption: on the hero the caption would float next to the title.
const PLACEHOLDER_PLAIN = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='400' height='225' viewBox='0 0 400 225'%3E%3Crect fill='%2314161d' width='400' height='225'/%3E%3C/svg%3E";

const realGames = () => games.filter((g) => !g.demo);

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
  if (!c.areas.length) c.areas.push({ ...AREA_DEFAULT, id: "subtitles", name: "زیرنویس" });
  // One subtitle region: the profile's area is the source of truth. An older saved
  // `subtitles_crop` is folded into that area once, then dropped.
  if (Array.isArray(c.subtitles_crop) && c.subtitles_crop.length === 4) {
    const area = c.areas.find((a) => a.id === "subtitles");
    if (area) {
      const clamp = (v, lo, hi) => Math.min(hi, Math.max(lo, Number(v) || 0));
      const x = clamp(c.subtitles_crop[0], 0, 0.98);
      const y = clamp(c.subtitles_crop[1], 0, 0.98);
      area.x = x;
      area.y = y;
      area.w = Math.min(clamp(c.subtitles_crop[2], 0.02, 1), 1 - x);
      area.h = Math.min(clamp(c.subtitles_crop[3], 0.02, 1), 1 - y);
    }
    c.subtitles_crop = null;
  }
  c.style = { ...STYLE_DEFAULT, ...(c.style || {}) };
  c.profile_opts = { ...PROFILE_OPTS_DEFAULT, ...(c.profile_opts || {}) };
  c.profile_opts.more = c.profile_opts.more || {};
  c.fx_view = c.fx_view || {};
  c.active_glossary = Array.isArray(c.active_glossary) ? c.active_glossary : [];
  return c;
}

let saveRevision = 0;
function save(redraw = true) {
  if (!cfg) return;
  syncProfile();
  if (redraw) drawLayer();
  updateGlance();
  clearTimeout(saveTimer);
  const revision = ++saveRevision;
  $("#savedState").textContent = "در حال ذخیره…";
  localSaveAt = Date.now();
  saveTimer = setTimeout(async () => {
    saveTimer = null;
    try { await persistConfig(); }
    catch (e) {
      if (revision === saveRevision) $("#savedState").textContent = "ذخیره نشد";
      log({ error: String(e) });
      return;
    }
    if (revision === saveRevision) $("#savedState").textContent = "ذخیره شد";
  }, 150);
}
window.addEventListener("pagehide", () => {
  if (saveTimer) { clearTimeout(saveTimer); saveTimer = null; persistConfig().catch(() => {}); }
});

const allProfiles = () => [...(cfg?.builtins || []), ...(cfg?.profiles || [])];
function activeProfile() { return allProfiles().find((p) => p.id === cfg?.profile) || (cfg?.builtins || [])[0] || null; }
const isBuiltin = (p) => (cfg?.builtins || []).some((b) => b.id === p?.id);

function syncProfile() {
  if (!cfg) return;
  const p = activeProfile();
  if (!p || p.id !== cfg.profile) return;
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
  for (const area of cfg.areas) {
    area.enabled = cfg.shown?.[p.id]?.areas?.[area.id] ?? area.enabled;
  }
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
    check: '<path d="m5 12 4 4L19 6"/>', close: '<path d="M6 6l12 12M18 6 6 18"/>', trash: '<path d="M4 7h16M10 11v6M14 11v6M6 7l1 12a2 2 0 0 0 2 2h6a2 2 0 0 0 2-2l1-12M9 7V4h6v3"/>',
    clock: '<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>', heart: '<path d="M12 20s-8-5-8-11a4.5 4.5 0 0 1 8-3 4.5 4.5 0 0 1 8 3c0 6-8 11-8 11z"/>'
  };
  return `<svg class="ico" viewBox="0 0 24 24" aria-hidden="true">${icons[n] || icons.grid}</svg>`;
}
function hydrate(root = document) {
  root.querySelectorAll("[data-icon]").forEach((e) => {
    // Control Deck rail items carry the glyph in a dedicated tile.
    const host = e.querySelector(".lp-icon") || e;
    if (!host.querySelector("svg")) host.insertAdjacentHTML("afterbegin", icon(e.dataset.icon));
  });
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
  const control = inner.match(/<(?:input|select|textarea)\b[^>]*\bid="([\w-]+)"/)?.[1];
  return `<div class="field ${extra}"><label${control ? ` for="${control}"` : ""}>${label}</label>${inner}${help ? `<div class="muted small">${help}</div>` : ""}</div>`;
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

function selectRail(key) {
  $$(".lp-nav").forEach((row) => {
    const active = (row.dataset.view || row.dataset.setting || row.dataset.lpAction) === key;
    row.classList.toggle("active", active);
    if (active) row.setAttribute("aria-current", "page");
    else row.removeAttribute("aria-current");
  });
}
function setView(view, section = view) {
  if (view !== "translation-hub") $("#hubDialog")?.close();
  if (view !== "play") {
    $("#studioQuick")?.close();
    stopStudioDemo();
    document.documentElement.classList.remove("focus-view");
    $("#focusMode")?.classList.remove("on");
  }
  $$(".view").forEach((v) => v.classList.toggle("active", v.id === view));
  $("#crumb").textContent = {
    library: "کتابخانه بازی‌ها", "translation-hub": "مرکز بسته‌های ترجمه", play: "استودیوی ترجمه", settings: "مرکز تنظیمات", diagnostics: "عیب‌یابی"
  }[view] || view;
  document.body.dataset.view = view;
  // (the preview stream keeps running in the settings view too, so the Image tab shows a live picture)
  if (previewOn) startPreview(); else pausePreview();
  if (view === "play") {
    document.querySelector("main").scrollTop = 0;
    drawLayer();
    renderStudioQuick();
    updateGlance();
    startStudioStats();
  }
  else stopStudioStats();
  if (view === "library") {
    favFilter = section === "favorites";
    $("#favFilter").classList.toggle("active", favFilter);
    $("#favFilter").setAttribute("aria-pressed", String(favFilter));
    renderCards();
    // Reconcile with the backend on every entry: a folder removed outside the app must not keep
    // a phantom card when the player comes back to the library.
    loadGameAssets().then(() => {
      if (section === "roadmap" && $(".lp-nav.active")?.dataset.lpAction === "roadmap") {
        $("#releaseRadar").scrollIntoView({block:"start"});
      }
    });
  }
  if (view === "translation-hub") {
    document.querySelector("main").scrollTop = 0;
    renderTranslationHub();
    refreshIfDue();
  }
  if (view === "settings") {
    document.querySelector("main").scrollTop = 0;
    renderSettingsNav();
  }
  if (view === "diagnostics") startDiagnostics();
  else stopDiagnostics();
  selectRail(section);
  if (section === "library") $("#library")?.scrollIntoView({block:"start"});
}

let diagnosticsTimer = null;
let diagnosticsBusy = false;
const diagValue = (value, suffix = "") => value === null || value === undefined || value === "" ? "N/A" : `${esc(String(value))}${suffix}`;
const diagRow = (label, value, suffix = "") => `<div class="diag-row"><span>${esc(label)}</span><b>${diagValue(value, suffix)}</b></div>`;

async function refreshDiagnostics() {
  if (diagnosticsBusy || document.body.dataset.view !== "diagnostics" || document.hidden) return;
  diagnosticsBusy = true;
  // A backend call that waits on the network (the pack catalog) must never freeze the panel:
  // each probe settles to null after a few seconds and the panel renders what it has.
  const settle = (p, ms = 4000) => Promise.race([p, new Promise((r) => setTimeout(() => r(null), ms))]);
  try {
    // The three-folder health answer is local and quick; paint it as soon as it arrives instead of
    // waiting for the network-backed catalog probe.
    const projectTask = settle(invoke("project_health").catch(() => null), 2500);
    projectTask.then((project) => renderProjectHealth(project));
    const [perf, memory, packs, version, project] = await Promise.all([
      settle(invoke("perf_status").catch(() => null)),
      settle(invoke("memory_status").catch(() => null)),
      packCatalogLoaded ? packRows : null,
      settle(invoke("app_version").catch(() => null)),
      projectTask
    ]);
    const pipeline = perf?.pipeline || {};
    const scheduler = perf?.ocr_scheduler || {};
    const translation = perf?.translate || {};
    const cache = perf?.cache || {};
    const text = (id, value) => { const el = $(id); if (el) el.textContent = value === null || value === undefined || value === "" ? "—" : String(value); };
    // Legacy detail panels stay populated (they are kept in the DOM for compatibility).
    $("#diagSystem").innerHTML = [
      diagRow("نسخه", version || "N/A"),
      diagRow("نوع build", document.body.dataset.buildType || "N/A"),
      diagRow("دیسک/CPU", "N/A"),
      diagRow("بسته‌های نصب‌شده", Array.isArray(packs) ? packs.filter((p) => p.installed).length : null)
    ].join("");
    $("#diagPipeline").innerHTML = [
      diagRow("OCR درخواست‌شده", scheduler.requested),
      diagRow("OCR پردازش‌شده", scheduler.processed),
      diagRow("فریم ردشده", scheduler.skipped),
      diagRow("فریم تکراری", scheduler.deduplicated),
      diagRow("صف", pipeline.depth),
      diagRow("بازشروع worker", perf?.worker_restarts)
    ].join("");
    $("#diagTranslation").innerHTML = [
      diagRow("ترجمه میانگین", translation.avg, " ms"),
      diagRow("p50 / p95 / p99", translation.p50 != null ? `${translation.p50} / ${translation.p95 ?? "N/A"} / ${translation.p99 ?? "N/A"} ms` : null),
      diagRow("نمونه‌ها", translation.n),
      diagRow("cache hit", cache.hits),
      diagRow("cache miss", cache.misses),
      diagRow("حافظهٔ reviewed", memory?.entries)
    ].join("");
    $("#diagPackages").innerHTML = (Array.isArray(packs) ? packs.slice(0, 12) : []).map((p) =>
      diagRow(`${p.game}/${p.lang}`, packStatusText(p))
    ).join("") || diagRow("وضعیت", null);

    // KPI strip.
    const dedup = (Number(scheduler.deduplicated) || 0) + (Number(scheduler.skipped) || 0);
    const requested = Number(scheduler.requested) || 0;
    const memTotal = (Number(memory?.hits) || 0) + (Number(memory?.misses) || 0);
    const hitPct = memTotal ? Math.round(((Number(memory?.hits) || 0) / memTotal) * 100) : null;
    text("#kpiOcr", scheduler.processed ?? "—");
    text("#kpiOcrSub", `${scheduler.requested ?? 0} درخواست`);
    text("#kpiDedup", dedup);
    text("#kpiDedupSub", requested ? `${Math.round((dedup / requested) * 100)}٪` : "—");
    text("#kpiAvg", translation.avg != null ? `${toFaDigits(translation.avg)} ms` : "—");
    text("#kpiP95", translation.p95 != null ? `p95: ${toFaDigits(translation.p95)} ms` : "—");
    text("#kpiCache", hitPct != null ? `${toFaDigits(hitPct)}٪` : "—");
    text("#kpiCacheSub", `${memory?.hits ?? 0} / ${memory?.misses ?? 0}`);
    const heap = performance?.memory?.usedJSHeapSize;
    text("#kpiRam", Number.isFinite(heap) ? `${Math.round(heap / 1048576)} MB` : "—");
    text("#kpiRamSub", Number.isFinite(heap) ? t("حافظهٔ رابط (JS)") : t("در دسترس نیست"));

    // Chart from the last 12 real polls (the backend keeps no 60-minute history).
    const now = Date.now();
    const prev = diagLast;
    const delta = (value) => Math.max(0, (Number(value) || 0) - (Number(prev?.[value.key]) || 0));
    void delta;
    const sample = {
      translated: Math.max(0, (Number(memory?.misses) || 0) - (Number(prev?.memory?.misses) || 0)),
      cache: Math.max(0, (Number(memory?.hits) || 0) - (Number(prev?.memory?.hits) || 0)),
      skipped: Math.max(0, dedup - (Number(prev?.dedup) || 0)),
    };
    diagHistory.push(sample);
    if (diagHistory.length > 12) diagHistory.shift();
    diagLast = { memory: { hits: memory?.hits, misses: memory?.misses }, dedup };
    const max = Math.max(1, ...diagHistory.flatMap((s) => [s.translated, s.cache, s.skipped]));
    $("#diagChart").innerHTML = diagHistory.map((s, i) => {
      const h = (v) => `${Math.max(1, Math.round((v / max) * 100))}%`;
      const label = i === diagHistory.length - 1 ? "اکنون" : `−${diagHistory.length - 1 - i}`;
      return `<div class="chart-col"><div class="chart-stack"><i class="b3" style="height:${h(s.skipped)}"></i><i class="b2" style="height:${h(s.cache)}"></i><i class="b1" style="height:${h(s.translated)}"></i></div><span class="chart-label">${label}</span></div>`;
    }).join("");
    text("#diagChartNote", t("آخرین نمونه‌های این نشست؛ تاریخچهٔ ۶۰ دقیقه‌ای نگه داشته نمی‌شود"));

    // Subsystem health from existing status surfaces.
    const signedInstalled = (Array.isArray(packs) ? packs : []).some((p) => p.installed && p.signed);
    const ps5 = await settle(invoke("ps5_status").catch(() => null));
    const keysInVault = SECRET_KEYS.some((k) => String(cfg?.[k] || "").trim());
    const health = [
      ["موتور OCR", fpsLive ? "فعال" : "ایستا", fpsLive ? "g" : "dim"],
      ["مدل آفلاین", offlineReady ? "آماده" : "در دسترس نیست", offlineReady ? "g" : "dim"],
      ["صف ترجمه", `${pipeline.depth ?? 0}`, pipeline.depth > 0 ? "y" : "g"],
      ["کپچر", frameStatus || "منبع متصل نیست", frameStatus ? "g" : "dim"],
      ["بستهٔ نصب‌شده", signedInstalled ? "امضای معتبر" : "بستهٔ امضاشده نصب نیست", signedInstalled ? "g" : "dim"],
      ["کاتالوگ", packCatalogLoaded ? `${packRows.length} بسته` : "بارگذاری نشده", packCatalogLoaded ? "g" : "y"],
      ["PS5 Remote Play", ps5?.signed_in ? "وارد شده" : "غیرفعال", ps5?.signed_in ? "g" : "dim"],
      ["vault اعتبارنامه", keysInVault ? "کلید در پنجرهٔ اصلی" : "بدون اعتبارنامه", "dim"],
    ];
    $("#diagHealth").innerHTML = health.map(([name, value, cls]) =>
      `<div class="health-row"><span class="nm"><b>${esc(name)}</b></span><span class="val ${cls}">${esc(value)}</span></div>`
    ).join("");
    renderProjectHealth(project);
    $("#diagnosticsUpdated").textContent = `آخرین نمونه: ${new Date().toLocaleTimeString()}`;
    $("#diagLive")?.classList.remove("off");
    void now;
  } finally {
    diagnosticsBusy = false;
  }
}

let diagHistory = [];
let diagLast = null;

// Each folder answers for itself: translations, the app, the public site. The site is not shipped
// with the installed app, so its rows say "not available" in a release instead of failing.
const DIAG_STATES = { pass: "سالم", warn: "هشدار", fail: "خطا", na: "در دسترس نیست" };
function renderProjectHealth(report) {
  const host = $("#diagAreas");
  if (!host) return;
  const note = $("#diagAreasNote");
  const uiLoaded = typeof invoke === "function" && typeof platformChips === "function" && document.styleSheets.length > 0;
  if (!report || !Array.isArray(report.areas)) {
    host.innerHTML = `<div class="area-card" data-state="fail"><div class="area-head"><i class="dot"></i><b>پاسخ دریافت نشد</b></div><div class="area-row"><div class="area-row-top"><span class="nm">project_health</span><span class="area-badge fail">خطا</span></div><div class="dt">فرمان تشخیص پروژه پاسخ نداد.</div></div></div>`;
    if (note) note.textContent = "پاسخ سلامت پروژه دریافت نشد";
    return;
  }
  host.innerHTML = report.areas.map((area) => {
    const checks = Array.isArray(area.checks) ? [...area.checks] : [];
    if (area.id === "core") {
      checks.push({
        name: "اجرای رابط",
        state: uiLoaded ? "pass" : "fail",
        detail: uiLoaded
          ? `${document.styleSheets.length} شیوه‌نامه · ${$$("[data-view]").length} نما در همین پنجره`
          : "شیوه‌نامه یا اسکریپت رابط بارگذاری نشد",
      });
    }
    const state = checks.some((c) => c.state === "fail") ? "fail"
      : checks.some((c) => c.state === "warn") ? "warn"
      : checks.every((c) => c.state === "na") ? "na" : "pass";
    const rows = checks.map((c) => `
      <div class="area-row">
        <div class="area-row-top"><span class="nm">${esc(c.name)}</span><span class="area-badge ${esc(c.state)}">${esc(DIAG_STATES[c.state] || c.state)}</span></div>
        <div class="dt">${esc(c.detail)}</div>
      </div>`).join("");
    return `<div class="area-card" data-state="${state}">
      <div class="area-head"><i class="dot"></i><b>${esc(area.name)}</b><span class="area-root" title="${esc(area.root)}" dir="ltr">${esc(area.root)}</span></div>
      ${rows}
    </div>`;
  }).join("");
  if (note) note.textContent = `نسخهٔ ${report.version} · ${report.build} · ${new Date(report.checked_at_ms).toLocaleTimeString()}`;
}

function startDiagnostics() {
  stopDiagnostics();
  if (document.hidden) return;
  refreshDiagnostics();
  diagnosticsTimer = setInterval(refreshDiagnostics, 2000);
  $("#diagLive")?.classList.remove("off");
}
function stopDiagnostics() {
  if (diagnosticsTimer) clearInterval(diagnosticsTimer);
  diagnosticsTimer = null;
  $("#diagLive")?.classList.add("off");
}
document.addEventListener("visibilitychange", () => {
  if (document.body?.dataset?.view !== "diagnostics") return;
  if (document.hidden) stopDiagnostics();
  else startDiagnostics();
});

// Studio status strip and feed stats: the same diagnostics the Diagnostics view uses.
let studioTimer = null;
function startStudioStats() {
  stopStudioStats();
  refreshStudioStats();
  studioTimer = setInterval(refreshStudioStats, 2000);
}
function stopStudioStats() {
  if (studioTimer) clearInterval(studioTimer);
  studioTimer = null;
}
async function refreshStudioStats() {
  if (document.body?.dataset?.view !== "play") return;
  const [perf, memory] = await Promise.all([
    invoke("perf_status").catch(() => null),
    invoke("memory_status").catch(() => null),
  ]);
  const put = (id, value) => { const el = $(id); if (el) el.textContent = value === null || value === undefined || value === "" ? "—" : String(value); };
  put("#studioResolution", frameSize?.w && frameSize?.h ? `${frameSize.w}×${frameSize.h}` : "—");
  put("#studioFps", fpsLive ? String(fpsValue) : "0");
  put("#studioOcr", fpsLive ? t("فعال") : t("ایستا"));
  put("#studioQueue", perf?.pipeline?.depth);
  put("#studioAvg", perf?.translate?.avg != null ? `${toFaDigits(perf.translate.avg)} ms` : "—");
  put("#studioTranslated", memory?.entries);
  put("#studioReviewed", memory?.reviewed);
  put("#studioP95", perf?.translate?.p95 != null ? `${toFaDigits(perf.translate.p95)} ms` : "—");
  put("#studioCache", perf?.cache ? `${perf.cache.hits ?? 0} / ${perf.cache.misses ?? 0}` : "—");
  const badge = $("#studioLiveBadge");
  if (badge) {
    badge.querySelector(".statusdot")?.classList.toggle("on", !!fpsLive);
    badge.querySelector(".statusdot")?.classList.toggle("off", !fpsLive);
    badge.lastElementChild.textContent = fpsLive ? t("ترجمهٔ زنده") : t("در انتظار ترجمه");
  }
}

function renderLibrary() {
  let stored = [];
  try {
    stored = JSON.parse(localStorage.getItem("lingo.games") || "[]");
  } catch { stored = []; }
  stored = Array.isArray(stored) ? stored.filter(g => g && !g.demo).map(g => ({ translated: false, ...g })) : [];
  // Older builds shipped six games. This build has Grand Theft Auto VI only: replace that saved list once, and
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
  // The favourites filter is a transient view, not a saved preference: restoring it on launch
  // showed an empty library whenever the saved list had no favourite.
  favFilter = false;
  // The rail shortcuts are gone; a remembered "installed"/"coming-soon" mode from an older build
  // must not leave the grid filtered with no visible way back.
  libraryMode = "games";
  // A remembered selection may point at a sample card from the style review; the hero always
  // opens on a real game.
  if (!games.some((g) => g.id === selectedGameId && !g.demo)) selectedGameId = games.find((g) => !g.demo)?.id || games[0].id;
  $("#sortGames").value = sortMode;
  $("#favFilter").classList.toggle("active", favFilter);
  $("#favFilter").setAttribute("aria-pressed", String(favFilter));
  updateRailFilters();
  renderHero(); renderCards(); updateCounts();
}

// The backend re-supplies every game's cover as a multi-megabyte data URL on each launch
// (`game_assets`), and a game's platforms belong to the same validated `game.json`. Neither is
// written to webview storage: its quota is small, a full-size cover evicted the whole library
// (QuotaExceededError), and a stale card must not outlive the folder it came from. The player's own
// cover pick stays in `localCover` until the backend copy beside the game is written.
const storageGame = (g, withLocalCover) => {
  const copy = { ...g };
  delete copy.cover;
  delete copy.platforms;
  if (!withLocalCover) delete copy.localCover;
  return copy;
};
const saveGames = () => {
  const real = games.filter((g) => !g.demo && !g.catalogOnly);
  try {
    localStorage.setItem("lingo.games", JSON.stringify(real.map((g) => storageGame(g, true))));
  } catch {
    try { localStorage.setItem("lingo.games", JSON.stringify(real.map((g) => storageGame(g, false)))); } catch {}
  }
};
const saveSelection = () => {
  // Sample cards are a style-review aid: selecting one must not become the next launch's hero.
  if (String(selectedGameId).startsWith("demo-")) return;
  localStorage.setItem("lingo.selected", selectedGameId);
};

function gameImage(g) {
  if (g.cover && String(g.cover).startsWith("blob:")) return g.cover;
  if (g.localCover) return g.localCover;
  if (g.cover && String(g.cover).startsWith("data:image/")) return g.cover;
  return PLACEHOLDER_COVER;
}
// Each game's own folder holds validated `game.json` metadata (legacy `meta.json` is migrated
// by the backend) and a cover
// picture. A new game is a folder there — shipped from `lingoplay-translations/games`, or added in the data dir —
// not an entry in this file.
async function loadGameAssets() {
  // The marker tells the UI (and the QA suites) when the saved list has been replaced by the
  // backend's authoritative one. A failed read must not claim that.
  let reconciled = false;
  try {
    let assets = [];
    try { assets = await invoke("game_assets"); } catch { return; }
    if (!Array.isArray(assets)) return;
    reconciled = true;
    let added = false;
    for (const a of assets) {
      if (!a || !a.id) continue;
      const meta = a.meta && typeof a.meta === "object" ? a.meta : {};
      let g = games.find((x) => x.id === a.id);
      const displayName = meta.display_name || meta.name;
      if (!g && displayName) {
        g = { id: a.id, name: displayName, genre: meta.genre || "بازی", platforms: Array.isArray(meta.platforms) ? meta.platforms.slice() : [], steam: 0, translated: false };
        games.push(g);
        added = true;
      }
      if (!g) continue;
      delete g.catalogOnly;
      if (displayName) g.name = displayName;
      if (meta.genre) g.genre = meta.genre;
      if (meta.theme) g.theme = meta.theme;
      if (Array.isArray(meta.languages)) g.languages = meta.languages.slice();
      if (Array.isArray(meta.platforms)) g.platforms = meta.platforms.slice();
      if (Array.isArray(meta.profiles)) g.profiles = meta.profiles.slice();
      if (Array.isArray(meta.capabilities)) g.capabilities = meta.capabilities.slice();
      if (meta.translation_support && typeof meta.translation_support === "object") g.translationSupport = clone(meta.translation_support);
      if (meta.artwork && typeof meta.artwork === "object") g.artwork = clone(meta.artwork);
      g.packageType = a.package_type || meta.package_type || "reviewed-package";
      g.reviewedLanguages = Array.isArray(a.reviewed_languages) ? a.reviewed_languages.slice() : [];
      g.reviewedPackageInstalled = g.reviewedLanguages.length > 0;
      g.reviewedPackageStatus = g.reviewedPackageInstalled ? "installed" : "not-installed";
      g.gameDefinitionVersion = meta.game_definition_version || null;
      g.cover = a.cover || null;
      delete g.localCover;
    }
    saveGames();
    // A game folder that no longer exists must not leave a phantom card behind: the backend's
    // asset list is the authoritative set of installed games.
    const installed = new Set(assets.filter((a) => a && a.id).map((a) => a.id));
    for (const g of games) if (g.catalogOnly) installed.add(g.id);
    const kept = games.filter((g) => installed.has(g.id));
    if (kept.length !== games.length) {
      games = kept;
      if (!games.some((g) => g.id === selectedGameId)) {
        selectedGameId = games[0]?.id || selectedGameId;
        saveSelection();
      }
      saveGames();
      updateCounts();
      added = true;
    }
    if (added) updateCounts();
    reconcileCatalog();
  } finally {
    // The library is now reconciled with the backend (owner cover, console platforms, no phantom
    // card). Tests wait for this instead of sampling the saved list from the previous launch.
    document.body.dataset.assets = reconciled ? "ready" : "error";
  }
}
// A game folder can be added or removed outside the app (a package dropped into the data
// directory, or a synthetic/QA game deleted). Re-read the backend's authoritative asset list when
// the window regains focus, so a removed game cannot leave a phantom card until the next restart.
let gameAssetsSyncAt = 0;
function syncGameAssetsSoon() {
  const now = Date.now();
  if (now - gameAssetsSyncAt < 1500) return;
  gameAssetsSyncAt = now;
  loadGameAssets();
}
window.addEventListener("focus", syncGameAssetsSoon);
document.addEventListener("visibilitychange", () => { if (!document.hidden) syncGameAssetsSoon(); });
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
  $("#heroNumber").textContent = g.demo ? "S" : String(realGames().indexOf(g) + 1).padStart(2, "0");
  $("#heroTotal").textContent = String(realGames().length).padStart(2, "0");
  // Big command-center headline: the last word is the gold second line (PROJECT / NIGHTFALL).
  const words = String(g.name).trim().split(/\s+/);
  const tail = words.length > 1 ? words.pop() : "";
  $("#heroTitle").innerHTML = tail ? `${esc(words.join(" "))} <em>${esc(tail)}</em>` : esc(String(g.name));
  $("#heroGenre").textContent = g.genre || "بازی";
  if ($("#heroLanguages")) $("#heroLanguages").textContent = Array.isArray(g.languages) && g.languages.length ? g.languages.join(" · ") : "زبان مقصد از تنظیمات";
  const pack = packRows.find((p) => p.game === g.id && p.lang === "fa") || packRows.find((p) => p.game === g.id) || null;
  const ready = !!(pack && (pack.installed || pack.bundled));
  if ($("#heroPlatforms")) $("#heroPlatforms").innerHTML = platformChips(g.platforms);
  if ($("#heroMethod")) $("#heroMethod").innerHTML = methodBadge(translationMethod(pack));
  const actualPack = packRows.find((p) => p.game === g.id && (p.installed || p.bundled));
  const supportLabel = actualPack
    ? "بستهٔ بررسی‌شده نصب است"
    : g.packageType === "profile-only"
      ? "فقط پروفایل؛ ترجمهٔ بررسی‌شده نصب نیست"
      : "بستهٔ بررسی‌شده نصب نیست";
  if ($("#heroSupport")) $("#heroSupport").textContent = supportLabel;
  const launch = $("#heroLaunch");
  if (launch) {
    launch.disabled = !pack;
    launch.title = !pack ? t("برای این بازی بستهٔ ترجمه‌ای منتشر نشده است") : "";
    launch.innerHTML = `${icon("play")} ${ready ? t("شروع ترجمه") : pack ? t(packActionLabel(pack)) : t("بستهٔ ترجمه موجود نیست")}`;
  }
  const img = $("#heroImage");
  img.alt = g.name;
  $("#heroFallback").style.display = "none";
  img.style.display = "";
  img.onerror = () => { img.style.display = "none"; $("#heroFallback").style.display = "flex"; };
  img.onload = () => { img.style.display = ""; $("#heroFallback").style.display = "none"; };
  const src = gameImage(g);
  img.src = src === PLACEHOLDER_COVER ? PLACEHOLDER_PLAIN : src;
  if (g.artwork?.banner && !g.bannerLoaded && typeof invoke === "function") {
    g.bannerLoaded = true;
    invoke("game_artwork", { id: g.id, kind: "banner" }).then((response) => {
      if (response?.data) {
        g.banner = response.data;
        const banner = $("#hero");
        if (banner && selectedGameId === g.id) banner.style.setProperty("--hero-banner", `url("${response.data}")`);
      }
    }).catch(() => {});
  }
  $("#playingName").textContent = g.name;
}
// Compact platform marks: the console a title is listed for. The PlayStation button glyphs and the
// Xbox sphere are drawn inline (no vendor asset files, no external requests) and each chip keeps its
// name so it stays readable at small sizes and to a screen reader.
const PLATFORM_MARKS = {
  playstation: '<svg class="pm" viewBox="0 0 20 20" fill="currentColor" aria-hidden="true" focusable="false"><path d="M10 1.7 12.3 6H7.7z"/><rect x="1.6" y="7.5" width="4.3" height="4.3" rx=".5"/><circle cx="14.2" cy="9.7" r="2.15"/><path d="m8.4 14 3.2 3.2M11.6 14l-3.2 3.2" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/></svg>',
  xbox: '<svg class="pm" viewBox="0 0 20 20" fill="currentColor" aria-hidden="true" focusable="false"><circle cx="10" cy="10" r="8.4" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M4.7 4.9c3.1 1.8 7.5 6.2 10.1 9.4M15.3 4.9C12.2 6.7 7.8 11.1 5.2 14.3" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/></svg>',
};
const PLATFORM_LABELS = {
  ps5: { name: "PS5", full: "PlayStation 5", fa: "پلی‌استیشن ۵", mark: "playstation" },
  ps4: { name: "PS4", full: "PlayStation 4", fa: "پلی‌استیشن ۴", mark: "playstation" },
  "xbox-series": { name: "Xbox Series X|S", full: "Xbox Series X|S", fa: "ایکس‌باکس سری X|S", mark: "xbox" },
  xbox: { name: "Xbox", full: "Xbox", fa: "ایکس‌باکس", mark: "xbox" },
  "xbox-one": { name: "Xbox One", full: "Xbox One", fa: "ایکس‌باکس وان", mark: "xbox" },
};
function platformChips(platforms) {
  const seen = new Set();
  return (Array.isArray(platforms) ? platforms : []).map((value) => {
    const key = String(value).toLowerCase();
    const meta = PLATFORM_LABELS[key];
    if (!meta?.mark) return "";
    if (!meta.name || seen.has(meta.name)) return "";
    seen.add(meta.name);
    const mark = PLATFORM_MARKS[meta.mark] || "";
    return `<span class="platform${mark ? " has-mark" : ""}" title="${esc(meta.full || meta.fa)}" aria-label="${esc(meta.fa || meta.name)}">${mark}<span class="pname">${esc(meta.name)}</span></span>`;
  }).join("");
}
// The method is evidence, not marketing: a reviewed label needs validated reviewed data that is
// actually present. Otherwise the app's live OCR + AI translation is what runs.
function translationMethod(pack) {
  const reviewed = !!(pack && (pack.installed || pack.bundled));
  return reviewed
    ? { id: "reviewed", fa: "ترجمه اختصاصی", en: "REVIEWED TRANSLATION" }
    : { id: "live-ai", fa: "ترجمه زنده هوش مصنوعی", en: "LIVE AI TRANSLATION" };
}
function methodBadge(method) {
  return `<span class="method-badge ${method.id === "reviewed" ? "" : "live"}" title="${esc(method.en)}">${esc(method.fa)}</span>`;
}
function updateRailFilters() {
  $$("[data-rail-filter]").forEach((b) => {
    const mode = b.dataset.railFilter;
    const active = mode === "favourites" ? favFilter : libraryMode === mode;
    b.classList.toggle("active", !!active);
    b.setAttribute("aria-pressed", String(!!active));
  });
}

// The rail's three shortcuts drive the same library state as search/sort/favourites:
// installed (real package presence), coming-soon (the roadmap) and favourites.
function setLibraryFilter(mode) {
  if (mode === "favourites") {
    favFilter = !favFilter;
    libraryMode = "games";
    localStorage.setItem("lingo.favFilter", String(favFilter));
  } else {
    libraryMode = libraryMode === mode ? "games" : mode;
    favFilter = false;
    localStorage.setItem("lingo.favFilter", "false");
  }
  localStorage.setItem("lingo.libraryMode", libraryMode);
  const fav = $("#favFilter");
  if (fav) { fav.classList.toggle("active", favFilter); fav.setAttribute("aria-pressed", String(favFilter)); }
  updateRailFilters();
  renderCards();
  if (libraryMode === "coming-soon") {
    $(".roadmap-head")?.scrollIntoView({ behavior: "smooth", block: "start" });
  }
}

function renderCards() {
  let list = [...games];
  const query = ($("#search")?.value || "").trim().toLowerCase();
  if (query) list = list.filter((g) => `${g.name} ${g.aliases || ""}`.toLowerCase().includes(query));
  if (favFilter) list = list.filter((g) => g.fav);
  if (libraryMode === "installed") list = list.filter((g) => packRows.some((p) => p.game === g.id && (p.installed || p.bundled)));
  if (sortMode === "name") list.sort((a, b) => a.name.localeCompare(b.name));
  else if (sortMode === "fav") list.sort((a, b) => Number(!!b.fav) - Number(!!a.fav));
  else list.sort((a, b) => Number(!!b.translated) - Number(!!a.translated) || a.name.localeCompare(b.name));
  $("#cards").innerHTML = list.map((g) => {
    const demo = !!g.demo;
    // Offline translation pack for this game (Persian first), when the catalog lists one.
    const pack = packRows.find((p) => p.game === g.id && p.lang === "fa") || packRows.find((p) => p.game === g.id) || null;
    const key = pack ? packKey(pack.game, pack.lang) : "";
    const busy = !!pack && packBusy.has(key);
    const prog = busy ? packProgress[key] : null;
    const pct = prog && prog.total > 0 ? Math.max(0, Math.min(100, (prog.done / prog.total) * 100)) : 0;
    const status = pack ? packStatusText(pack) : "";
    const action = pack ? packActionLabel(pack) : "";
    const ready = !!(pack && (pack.installed || pack.bundled) && !hasPackUpdate(pack));
    const method = translationMethod(pack);
    const busyLabel = prog ? t("در حال دانلود...") : t("در حال پردازش…");
    const primary = demo
      ? `<button class="cardplay" type="button" disabled title="کارت نمونه">${t("نمونه")}</button>`
      : ready
      ? `<button class="cardplay" type="button">${icon("play")} ${t("شروع ترجمه")}</button>`
      : pack
        ? `<button class="cardpackbtn primary" type="button" data-game="${esc(pack.game)}" data-lang="${esc(pack.lang)}" ${busy ? "disabled" : ""}>${busy ? busyLabel : t(action)}</button>`
        : `<button class="cardplay" type="button" disabled title="${t("برای این بازی بستهٔ ترجمه‌ای منتشر نشده است")}">${t("بستهٔ ترجمه موجود نیست")}</button>`;
    const packHtml = !pack ? "" : `
        <div class="cardpack" data-pack="${esc(key)}">
          ${busy
            ? `<div class="pack-progress"><div class="pack-progress-bar" style="width:${pct.toFixed(1)}%"></div></div><div class="muted small pack-bytes">${fmtBytes(prog?.done || 0)} / ${fmtBytes(prog?.total || pack.size || 0)}</div>`
            : `<div class="muted small">${esc(status)}</div>`}
        </div>`;
    return `
    <article class="gamecard ${g.id === selectedGameId ? "selected" : ""}" data-id="${esc(g.id)}">
      <div class="cover">
        <img class="photo" src="${esc(gameImage(g))}" alt="">
        <button type="button" class="favmark ${g.fav ? "on" : ""}" data-fav title="${t("علاقه‌مندی")}" aria-label="${t("علاقه‌مندی")}" aria-pressed="${!!g.fav}">${g.fav ? "♥" : "♡"}</button>
        <span class="cardnum">${demo ? `S${esc(g.id.replace("demo-", ""))}` : String(realGames().indexOf(g) + 1).padStart(2, "0")}</span>
      </div>
      <div class="cardbody">
        <div class="cardtitle">${esc(g.name)}</div>
        <div class="cardline">
          <div class="platforms">${platformChips(g.platforms)}</div>
          ${demo ? `<span class="method-badge">${t("نمونه")}</span>` : methodBadge(method)}
        </div>
        ${packHtml}
        <div class="cardactions">${primary}</div>
      </div>
    </article>`;
  }).join("");
  if (libraryMode === "coming-soon") {
    $("#cards").innerHTML = `<div class="library-empty-note">بازی‌های به‌زودی در بخش نقشهٔ راه همین صفحه‌اند؛ این فهرست فقط اطلاعات رسمی انتشار را نشان می‌دهد.</div>`;
  } else if (!list.length) {
    $("#cards").innerHTML = `<div class="library-empty-note">بازی‌ای با این فیلتر پیدا نشد.</div>`;
  }
  $$("#cards .gamecard").forEach((card) => {
    card.addEventListener("click", (e) => {
      if (e.target.closest(".favmark, .cardplay, .cardpack")) return;
      selectGame(card.dataset.id);
    });
    card.querySelector(".favmark")?.addEventListener("click", (e) => { e.stopPropagation(); toggleFav(card.dataset.id); });
    card.querySelector(".cardplay")?.addEventListener("click", (e) => {
      e.stopPropagation();
      selectGame(card.dataset.id);
      launchSelectedGame();
    });
    card.querySelectorAll(".cardpackbtn").forEach((b) => b.addEventListener("click", (e) => { e.stopPropagation(); installPack(b.dataset.game, b.dataset.lang); }));
  });
}
function selectGame(id) {
  selectedGameId = id; saveSelection(); renderHero();
  $$("#cards .gamecard").forEach((c) => c.classList.toggle("selected", c.dataset.id === id));
  updateGlance();
}
function launchSelectedGame() {
  const game = selectedGameId;
  const installed = packRows.find(p => p.game === game && p.installed && p.lang === cfg.target_lang)
    || packRows.find(p => p.game === game && p.installed);
  if (installed) {
    const profiles = gameProfiles(game);
    const preferred = profiles.find(p => p.id === cfg.profile)
      || profiles.find(p => p.id === cfg.game_profiles?.[game]);
    const profile = preferred || profiles.find(p => p.id.startsWith(`data:${game}:`)) || profiles[0];
    if (profile && profile.id !== cfg.profile) chooseProfile(profile.id);
    if (!profile) loadGamePacksFor(game);
  }
  setView("play");
}
function toggleFav(id) {
  const g = games.find((x) => x.id === id);
  if (g) { g.fav = !g.fav; saveGames(); renderCards(); }
}
function updateCounts() { $("#count").textContent = String(realGames().length).padStart(2, "0"); }

// ---------------------------------------------------------------- roadmap ----------------------------------------------------------------
// The Coming Soon list is read-only metadata from the Rust side
// (`lingoplay-translations/roadmap.json`). It is deliberately separate from installed games and
// offers no play, download, profile, or translation-support action.
// Grouped filters: a family of platforms instead of one store listing.
const ROADMAP_PLATFORM_GROUPS = {
  playstation: ["ps4", "ps5"],
  xbox: ["xbox-one", "xbox-series"],
};
let roadmapGames = [];
let roadmapLoaded = false;

function roadmapLang() {
  const lang = String(cfg?.ui_lang || document.documentElement.lang || "fa").toLowerCase();
  return ["fa", "en"].includes(lang) ? lang : "fa";
}
function roadmapLocalized(map) {
  if (!map || typeof map !== "object") return "";
  return String(map[roadmapLang()] || map.fa || map.en || "");
}
const trackedTitles = new Set();
try {
  const saved = JSON.parse(localStorage.getItem("lingo.tracked") || "[]");
  if (Array.isArray(saved)) saved.forEach(id => trackedTitles.add(id));
} catch { /* Storage is optional. */ }
function updateRadar() {
  const number = n => n.toLocaleString(roadmapLang());
  $("#releaseTotal").textContent = number(roadmapGames.length);
  $("#releaseTracked").textContent = number(roadmapGames.filter(g => trackedTitles.has(g.id)).length);
  $("#releaseReady").textContent = packCatalogLoaded ? number(packRows.filter(p =>
    (p.signed || p.installed || p.bundled) && roadmapGames.some(g => g.id === p.game)).length) : "—";
  $("#releaseStandby").textContent = `STANDBY / ${String(roadmapGames.length).padStart(2, "0")}`;
}
// Cover art for the roadmap: a deterministic inline SVG scene per title (no external image, no
// vendor asset) so the list reads like a shelf of upcoming releases instead of plain text cards.
function roadmapArt(i) {
  const hue = [41, 199, 162, 279, 22, 322, 186, 96, 258, 12, 172, 52][i % 12];
  const sky = `<svg xmlns="http://www.w3.org/2000/svg" width="640" height="400" viewBox="0 0 640 400">` +
    `<defs><linearGradient id="s" x1="0" y1="0" x2="1" y2="1">` +
    `<stop offset="0" stop-color="hsl(${hue} 34% 26%)"/><stop offset=".62" stop-color="hsl(${hue} 26% 14%)"/><stop offset="1" stop-color="#0a0d13"/></linearGradient>` +
    `<linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#fff" stop-opacity=".16"/><stop offset="1" stop-color="#fff" stop-opacity="0"/></linearGradient></defs>` +
    `<rect width="640" height="400" fill="url(#s)"/>` +
    `<circle cx="${90 + (i * 37) % 120}" cy="${70 + (i * 29) % 60}" r="${34 + (i % 4) * 9}" fill="hsl(${hue} 62% 62%)" opacity=".22"/>` +
    `<path d="M0 292 88 232 150 268 214 214 292 274 372 208 436 268 512 206 590 262 640 236V400H0Z" fill="hsl(${hue} 22% 10%)" opacity=".9"/>` +
    `<path d="M0 330 132 296 214 320 330 286 452 322 560 294 640 318V400H0Z" fill="#070a0f" opacity=".85"/>` +
    `<g fill="hsl(${hue} 60% 70%)" opacity=".5">` +
    [0, 1, 2, 3, 4, 5].map((k) => `<rect x="${60 + k * 92}" y="${112 + (k % 3) * 26}" width="${5 + (k % 3) * 3}" height="${5 + (k % 3) * 3}" rx="1"/>`).join("") +
    `</g>` +
    `<rect width="640" height="400" fill="url(#g)"/>` +
    `<text x="26" y="372" font-family="Arial Black,Arial" font-size="120" font-weight="900" fill="#ffffff14">${String(i + 1).padStart(2, "0")}</text>` +
    `</svg>`;
  return "data:image/svg+xml;charset=utf-8," + encodeURIComponent(sky);
}
function renderRoadmap() {
  const box = $("#roadmap");
  if (!box) return;
  const query = ($("#roadmapSearch")?.value || "").trim().toLowerCase();
  const platform = $("#roadmapPlatform")?.value || "all";
  updateRadar();
  const list = roadmapGames.filter((g) => {
    if ($("#roadmapTracked").getAttribute("aria-pressed") === "true" && !trackedTitles.has(g.id)) return false;
    const platforms = Array.isArray(g.platforms) ? g.platforms : [];
    if (platform !== "all") {
      const group = ROADMAP_PLATFORM_GROUPS[platform];
      if (group) {
        if (!platforms.some((p) => group.includes(p))) return false;
      } else if (!platforms.includes(platform)) return false;
    }
    if (!query) return true;
    const hay = [g.display_name, g.edition, ...Object.values(g.genre || {}), ...Object.values(g.note || {})].join(" ").toLowerCase();
    return hay.includes(query);
  });
  if ($("#roadmapCount")) $("#roadmapCount").textContent = String(list.length).padStart(2, "0");
  if (!roadmapLoaded) {
    box.innerHTML = `<div class="roadmap-empty">نقشهٔ راه در دسترس نیست.</div>`;
    return;
  }
  if (!list.length) {
    box.innerHTML = `<div class="roadmap-empty">عنوانی با این فیلتر پیدا نشد.</div>`;
    return;
  }
  box.innerHTML = list.map((g, i) => {
    const note = roadmapLocalized(g.note);
    const genre = roadmapLocalized(g.genre);
    const source = Array.isArray(g.sources) ? g.sources.find((s) => /^https:\/\//.test(String(s))) : "";
    const platforms = platformChips(g.platforms);
    const available = packRows.some(p => p.game === g.id && (p.signed || p.installed || p.bundled));
    return `<article class="roadmap-card" data-id="${esc(g.id)}">
      <div class="roadmap-art">
        <img class="roadmap-cover" src="${g.cover ? esc(g.cover) : roadmapArt(i)}" alt="">
        <button type="button" class="roadmap-watch" aria-label="پیگیری ${esc(g.display_name)}" aria-pressed="${trackedTitles.has(g.id)}">${icon("heart")}</button>
        <span class="soon-tag"><i class="pulse"></i>${available ? "منتشر شده" : "به‌زودی"}</span>
        <span class="roadmap-code">LP / ${String(i + 1).padStart(2, "0")}</span>
      </div>
      <div class="roadmap-body">
        <div class="roadmap-meta">
          <span class="roadmap-status">در نقشهٔ راه</span>
          <span class="roadmap-genre">${esc(genre)}</span>
        </div>
        <h3 class="roadmap-title"${note ? ` title="${esc(note)}" aria-description="${esc(note)}"` : ""}>${esc(g.display_name)}</h3>
        ${note ? `<p class="roadmap-note">${esc(note)}</p>` : ""}
        <div class="roadmap-platforms">${platforms}</div>
        <div class="roadmap-foot">${available ? '<button type="button" class="release-open">مشاهدهٔ بسته</button>' : "<span>بدون بستهٔ ترجمه</span>"}${source ? `<button type="button" class="roadmap-source" data-url="${esc(source)}">منبع رسمی</button>` : ""}</div>
      </div>
    </article>`;
  }).join("");
  box.querySelectorAll(".roadmap-source").forEach((b) => b.addEventListener("click", () => {
    invoke("open_project_link", { url: b.dataset.url }).catch((e) => toast(String(e)));
  }));
}
async function loadRoadmap() {
  try {
    const list = await invoke("roadmap_games");
    roadmapGames = Array.isArray(list) ? list.filter((g) => g && typeof g.id === "string" && typeof g.display_name === "string") : [];
    roadmapLoaded = true;
  } catch {
    roadmapGames = [];
    roadmapLoaded = false;
  }
  renderRoadmap();
  renderTranslationHub();
}


// ---------------------------------------------------------------- settings navigation ----------------------------------------------------------------

const SETTING_TABS = [
  ["source", "monitor", "ورودی تصویر", "CAPTURE", "منبع و کیفیت دریافت تصویر"],
  ["translator", "chip", "ترجمه", "AI ENGINE", "موتور ترجمه و بهبود پردازش متن"],
  ["subtitle", "caption", "زیرنویس", "SUBTITLE HUD", "ظاهر و محل نمایش متن"],
  ["image", "image", "تصویر", "IMAGE TUNE", "تنظیم خوانایی تصویر بازی"],
  ["system", "sliders", "عمومی و FPS", "SYSTEM / HUD", "رفتار برنامه و نشانگر نرخ فریم"],
  ["obs", "obs", "استریم و OBS", "STREAM / OBS", "تنظیم خروجی اورلی برای استریم"],
  ["update", "update", "به‌روزرسانی", "UPDATE / INSTALL", "بررسی نسخه و دریافت نصب‌کننده"],
  ["support", "support", "پشتیبانی", "HELP DESK", "راهنما و گزارش مشکل"],
  ["timing", "bolt", "زمان‌بندی", "OCR TIMING", "زمان‌بندی خواندن و ترجمه", "source"],
  ["show", "monitor", "نمایش و شبکه", "DISPLAY", "اورلی، دوربین مجازی و شبکه", "system"],
  ["snapshot", "image", "اسنپ‌شات", "SNAPSHOT", "گرفتن و ترجمهٔ تصویر", "system"]
];
const eliteIcon = key => `<svg class="elite-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="${elitePaths[key]}"/></svg>`;
const TAB_TARGETS = { ai: "translator", subtitles: "subtitle", source: "source" };

function renderSettingsNav(redrawBody = true) {
  if (!redrawBody && $("#settingsnav button")) return;
  const panel = $("#settingsbody");
  panel.oninput = e => paintRange(e.target);
  const nav = $("#settingsnav");
  nav.innerHTML = `<div class="nav-title">CONFIG MODULES / 08</div><div class="nav-grid">` +
    SETTING_TABS.filter(tab => !tab[5]).map(([id, ic, label, code], i) =>
      `<button data-tab="${id}">${eliteIcon(ic)}<span><strong>${label}</strong><small>${code}</small></span><span class="num">0${i+1}</span></button>`
    ).join("") + "</div>";
  $$("#settingsnav button[data-tab]").forEach(b => b.addEventListener("click", () => {
    openSettingTab(b.dataset.tab);
    document.querySelector("main").scrollTop = 0;
  }));
  // A settings change echoes back as a "config" event. Re-rendering the open panel there would
  // throw away in-flight results (the translation test, memory stats, snapshot status), so the
  // event only refreshes the navigation; the panel already shows what the user just changed.
  if (redrawBody) openSettingTab(currentTab);
}
function paintRange(el) {
  if (el.type !== "range") return;
  el.style.setProperty("--progress", `${100 * (el.valueAsNumber - Number(el.min)) / (Number(el.max) - Number(el.min))}%`);
}
function openSettingTab(tabId) {
  const id = TAB_TARGETS[tabId] || tabId;
  if (!SETTING_TABS.some((x) => x[0] === id)) return;
  currentTab = id;
  const group = SETTING_TABS.find(tab => tab[0] === id)[5] || id;
  $$("#settingsnav button[data-tab]").forEach(b => {
    b.classList.toggle("active", b.dataset.tab === group);
    b.setAttribute("aria-pressed", String(b.dataset.tab === group));
  });
  if (document.body.dataset.view === "settings") selectRail($(`.lp-nav[data-setting="${id}"]`) ? id : "settings");
  renderSettingBody(id);
}
const moduleDefaults = {
  source: ["بازنشانی پیش‌نمایش", { preview_width:0, preview_auto:false, picture_4k:false, preview_fps:60 }],
  system: ["بازنشانی نشانگر", { fps_style:"neon", fps_corner:"top-right", fps_badge:false }],
  translator: ["انتخاب موتور پیش‌فرض", { engine:"local" }],
  obs: ["بازنشانی پورت", { obs_port:4455 }],
  subtitle: ["بازنشانی ظاهر زیرنویس", { font_size:26, bg_opacity:0.65, font_family:"Vazirmatn", text_color:"#ffffff" }]
};
function renderSettingBody(id) {
  const tab = SETTING_TABS.find((x) => x[0] === id);
  const body = $("#settingsbody");
  if (!tab || !body) return;
  const group = tab[5] || id;
  const number = SETTING_TABS.findIndex(t => t[0] === group) + 1;
  const related = SETTING_TABS.filter(t => (t[5] || t[0]) === group && t !== tab);
  const reset = moduleDefaults[id];
  body.innerHTML = `<header class="panel-head"><div class="module-icon">${eliteIcon(tab[1])}</div>
    <div><h2>${tab[2]}</h2><p>${tab[4]}</p></div><span class="module-code">0${number} / ${tab[3]}</span></header>
    <div class="panel-body"><div id="setting-${id}"></div></div>
    <footer class="footer"><code>LP / SOVEREIGN / ELITE MAX</code>
      ${reset ? `<button class="btn" id="resetSection">${eliteIcon("reset")}${reset[0]}</button>` : ""}
      ${related.map(t => `<button class="btn" data-related="${t[0]}">${eliteIcon(t[1])}${t[2]}</button>`).join("")}</footer>`;
  body.querySelectorAll("[data-related]").forEach(b => b.onclick = () => {
    openSettingTab(b.dataset.related);
    body.scrollIntoView({block:"start"});
  });
  const root = $(`#setting-${id}`);
  if (reset) $("#resetSection").onclick = () => {
    if (!window.confirm(`${reset[0]}؟`)) return;
    if (id === "source") autoRevision++;
    Object.assign(id === "subtitle" ? cfg.style : cfg, reset[1]);
    save();
    paintFps();
    syncToggleButtons();
    renderSettingBody(id);
  };
  ({
    source: renderSource, image: renderImage, timing: renderTiming, obs: renderObs,
    translator: renderTranslator, subtitle: renderSubtitle, show: renderShow, system: renderSystem,
    snapshot: renderSnapshot, support: renderSupport,
    update: renderUpdate
  })[id]?.(root);
  root.querySelectorAll("input[type=range]").forEach(paintRange);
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

const previewWidths = { SD:720, HD:1280, FHD:1920, "2K":2560, "4K":3840 };
function bindPreviewChoices(root) {
  const paint = () => {
    for (const b of root.querySelectorAll("[data-val]")) {
      const selected = b.closest(".seg") ? previewWidths[b.dataset.val] === (cfg.preview_width || (cfg.picture_4k ? 3840 : 1920))
        : Number(b.dataset.val) === cfg.preview_fps;
      b.classList.toggle("active", selected);
      b.setAttribute("aria-pressed", String(selected));
    }
    $("#autoPreview").setAttribute("aria-pressed", String(!!cfg.preview_auto));
    $("#preview_fps").value = cfg.preview_fps;
    $("#preview_fps-val").textContent = `${cfg.preview_fps} FPS`;
  };
  const change = (key, value) => {
    autoRevision++;
    cfg.preview_auto = false;
    cfg[key] = value;
    paint();
    paintRange($("#preview_fps"));
    save(false);
  };
  root.querySelectorAll("[data-val]").forEach(b => b.onclick = () => b.closest(".seg")
    ? change("preview_width", previewWidths[b.dataset.val]) : change("preview_fps", Number(b.dataset.val)));
  $("#preview_fps").oninput = e => change("preview_fps", Number(e.target.value));
  $("#autoPreview").onclick = runAutoPreview;
  paint();
  paintRange($("#preview_fps"));
}

function renderSource(root) {
  root.innerHTML = `
    <div class="elite-row"><div><h4>منبع دریافت تصویر</h4><p>پنجره، کارت کپچر، صفحه‌نمایش یا Xbox/PS5 را انتخاب کنید.</p></div>
    <div class="row"><select aria-label="منبع دریافت تصویر" id="window_title" class="grow"></select><button id="refresh-windows" class="btn icon" data-icon="refresh" title="${t("بازخوانی فهرست")}"></button></div></div>
    <div id="source-capture-info" class="muted small" style="margin-top:4px"></div>
    <div id="source-part" class="part-row ${cfg.source_crop ? "" : "hidden"}"><div class="grow"><b>${t("بخشی از پنجره")}</b><span id="source-part-state" class="muted small"> ${cfg.source_crop ? t("انتخاب شده") : t("همهٔ پنجره")}</span></div><button id="source-part-choose" class="btn">${t("انتخاب ناحیه")}</button><button id="source-part-clear" class="link">${t("همهٔ پنجره")}</button></div>
    <div id="source-status" class="callout"></div>
    <div class="elite-row"><div><h4>وضوح پیش‌نمایش</h4><p>عرض تصویر را انتخاب کنید. ارتفاع متناسب با تصویر اصلی تنظیم می‌شود.</p>
      <button class="btn" id="autoPreview">تنظیم خودکار</button></div>${eliteResolution}</div>
    <div class="elite-row"><div><h4>نرخ فریم پیش‌نمایش</h4><p>حداکثر سرعت نمایش تصویر در استودیو، متناسب با توان دستگاه.</p>
      <button class="btn" id="goTiming">زمان‌بندی خواندن متن</button></div><div>${eliteRates}
      ${range("preview_fps",cfg.preview_fps,1,240,1,"نرخ دلخواه")}</div></div>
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
  bindPreviewChoices(root);
  $("#goTiming").onclick = () => {
    openSettingTab("timing");
    $("#settingsbody").scrollIntoView({block:"start"});
  };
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
    ${range("image_brightness", num(c.image_brightness, 0), -100, 100, 1, "روشنایی", "تصویر را تیره یا روشن میکند.")}
    ${range("image_contrast", num(c.image_contrast, 0), -100, 100, 1, "کنتراست", "تاریکیها را عمیق و روشنیها را روشنتر میکند.")}
    ${range("image_saturation", num(c.image_saturation, 100), 0, 200, 5, "اشباع رنگ", "۱۰۰ حالت اصلی و صفر سیاهوسفید است.")}
    ${range("image_sharpness", num(c.image_sharpness, 0), 0, 100, 5, "تیزی لبهها", "مقدار بالا هاله ایجاد میکند و از پردازنده بیشتر میگیرد.")}
    ${field("استاندارد رنگ", select("image_matrix", [["auto", "خودکار"], ["709", "BT.709"], ["601", "BT.601"]], c.image_matrix), "اگر رنگها سبز یا صورتی شدند، استاندارد را عوض کنید.")}
    ${field("محدودهٔ رنگ", select("image_range", [["auto", "خودکار"], ["limited", "محدود (۱۶–۲۳۵)"], ["full", "کامل (۰–۲۵۵)"]], c.image_range), "تصویر خاکستری و کم رنگ معمولاً یعنی باید «کامل» انتخاب شود.")}
    <h3>${t("پیش‌نمایش تصویر")}</h3>
    <div style="position:relative;background:#000;border:1px solid #2a2d38;border-radius:10px;overflow:hidden;aspect-ratio:16/9;max-height:320px">
      <img id="imgPreview" alt="" style="width:100%;height:100%;object-fit:contain;display:block">
      <span id="imgPreviewFps" style="position:absolute;top:8px;left:8px;background:#000a;color:#3ef0d8;padding:3px 8px;border-radius:6px;font-size:11px;font-variant-numeric:tabular-nums">۰ FPS</span>
    </div>
    <div class="row" style="margin-top:8px"><button id="imgPreviewRefresh" class="btn" type="button">${t("به‌روزرسانی پیش‌نمایش")}</button></div>
    <button id="reset-image" class="btn">${t("بازنشانی تنظیمات تصویر")}</button>`;
}
function renderSystem(root) {
  root.innerHTML = `${switchRow("fps_badge", "نمایش نشانگر FPS روی تصویر", cfg.fps_badge)}
    <h3>طرح نشانگر</h3><div class="fps-samples">${FPS_STYLES.map(([v,label]) =>
    `<button class="fps-pick" data-pick="${v}" aria-pressed="${v === (cfg.fps_style || "neon")}">
    <span class="fps-badge" data-style="${v}" dir="ltr">60 FPS</span><small>${label}</small></button>`).join("")}</div>
    ${field("محل نمایش",select("fps_corner",[["top-right","بالا راست"],["top-left","بالا چپ"],["bottom-right","پایین راست"],["bottom-left","پایین چپ"]],cfg.fps_corner))}
    ${switchRow("update_check","بررسی خودکار به‌روزرسانی",cfg.update_check)}`;
  $("#fps_corner").onchange = e => { cfg.fps_corner = e.target.value; paintFps(); save(false); };
  $("#update_check").onchange = e => { cfg.update_check = e.target.checked; save(false); };
  bindOnce($("#fps_badge"), "change", (e) => { cfg.fps_badge = e.target.checked; save(false); paintFps(); syncToggleButtons(); });
  $$(".fps-samples .fps-pick").forEach((btn) => bindOnce(btn, "click", () => {
    cfg.fps_style = btn.dataset.pick;
    $$(".fps-samples .fps-pick").forEach(b => b.setAttribute("aria-pressed",String(b === btn)));
    save(false); paintFps();
  }));
}
function bindImageForm() {
  for (const id of ["image_matrix","image_range"]) {
    bindOnce($(`#${id}`),"change",e => { cfg[id] = e.target.value; save(false); });
  }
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
    Object.assign(cfg, { image_brightness: 0, image_contrast: 0, image_saturation: 100, image_sharpness: 0, image_matrix: "auto", image_range: "auto" });
    renderImage($("#setting-image")); applyImageFilters(); save(false);
  });
}
// The picture's look, as CSS filters, for the JPEG preview path and the Image tab's own preview
// (a capture card's YUY2 is filtered on the GPU by the shader in pullPreview instead).
let imgPreviewTimer = 0;
// Automatic preview: try 4K → 2K → 1080p → 720p and keep the first that stays smooth (50+ fps),
// so the app runs at the highest quality and frame rate this machine actually holds.
let autoRevision = 0;
async function runAutoPreview() {
  if (!frameSize.w || !previewOn) { toast(t("اول یک منبع تصویر انتخاب کنید.")); return; }
  const revision = ++autoRevision;
  const steps = [[3840, "۴K"], [2560, "۲K"], [1920, "۱۰۸۰p"], [1280, "۷۲۰p"]];
  let chosen = steps[steps.length - 1];
  toast(t("تنظیم خودکار: در حال آزمایش سیستم…"));
  for (const [w, label] of steps) {
    cfg.preview_auto = true; cfg.preview_width = w; cfg.preview_fps = 60;
    try { await persistConfig(); } catch { /* keep going */ }
    await new Promise((r) => setTimeout(r, 4500));
    if (revision !== autoRevision) return;
    chosen = [w, label];
    if (fpsValue >= 45) break;
  }
  cfg.preview_auto = true; cfg.preview_width = chosen[0]; cfg.preview_fps = 60;
  try { await persistConfig(); } catch { /* keep going */ }
  toast(t("حالت خودکار: {label} / ۶۰ فریم", { label: chosen[1] }));
  if ($("#setting-source")) bindPreviewChoices($("#setting-source"));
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
    ["capture_fps", "تصاویر خواندن متن (در ثانیه)", 1, 60, 1, "افزایش تعداد تصاویر، مصرف پردازنده را بالا می‌برد."],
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
  for (const [k, min, max, step] of [["capture_fps", 1, 60, 1], ["interval_ms", 16, 1000, 2], ["stable_ms", 0, 1500, 10], ["clear_after_ms", 50, 3000, 10]]) {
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
  bindOnce($("#timing-reset"), "click", () => { cfg.timing_custom = false; renderSettingBody("timing"); save(false); });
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
  $("#obs_password")?.addEventListener("input", (e) => { markSecret("obs_password", e.target.value); cfg.obs_password = e.target.value; save(false); });
  $("#obs_password")?.addEventListener("keydown", (e) => { if (e.key === "Enter") $("#obs-connect")?.click(); });
  $("#obs-connect")?.addEventListener("click", async () => {
    const st = $("#obs-status");
    if (st) st.textContent = t("در حال اتصال به OBS...");
    const canvas = root.querySelector("#obs-canvas");
    const button = root.querySelector("#obs-connect");
    button.disabled = true;
    canvas.textContent = "اندازهٔ بوم: —";
    try {
      await persistConfig();
      const { obs } = await invoke("list_sources");
      st.textContent = obs?.ok ? `اتصال برقرار شد. ${obs.sources.length} منبع در «ورودی تصویر» در دسترس است.` :
        "اتصال برقرار نشد. پورت، رمز و وضعیت WebSocket در OBS را بررسی کنید.";
      if (obs?.canvas) canvas.textContent = `اندازهٔ بوم OBS: ${obs.canvas.w} × ${obs.canvas.h}`;
    } catch { st.textContent = "بررسی اتصال OBS انجام نشد."; }
    finally { button.disabled = false; }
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
    <p>${studioEngine()?.id === "pack" ? packNotice() : "آنلاین: سرویس‌های ترجمه و هوش مصنوعی ابری. آفلاین: مدل نصب‌شده یا Ollama / LM Studio روی همین رایانه. بستهٔ فارسی بازی برای جمله‌های موجود، بدون اینترنت استفاده می‌شود."}</p>
    <div id="engines" class="engines"></div>
    <div id="engine-fields"></div>
    <p class="vault-hint">کلیدها با DPAPI ویندوز رمزنگاری می‌شوند و فقط به پنجرهٔ اصلی برگردانده می‌شوند.</p>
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
  try {
    const u = new URL(String(url || ""));
    if (u.username || u.password) return false;
    return ["localhost", "127.0.0.1", "::1"].includes(u.hostname);
  } catch { return false; }
}
function engineNeedsKey(id = cfg.engine) {
  if (id === "claude") return !String(cfg.claude_key || "").trim() && !isLocalUrl(cfg.claude_base_url);
  if (id === "openai") return !String(cfg.openai_key || "").trim() && !isLocalUrl(cfg.openai_base_url);
  if (id === "custom") return !String(cfg.custom_base_url || "").trim();
  if (id === "deepl") return !String(cfg.deepl_key || "").trim();
  if (id === "azure") return !String(cfg.azure_key || "").trim();
  if (id === "google") return !String(cfg.google_key || "").trim();
  if (id === "libre") return !String(cfg.libre_url || "").trim();
  return false;
}
function updateAiSetupBanner() {
  const b = $("#ai-setup-banner");
  if (b) b.classList.toggle("hidden", studioEngine()?.id === "pack" || !["claude", "openai", "custom", "deepl", "azure", "google", "libre"].includes(cfg.engine) || !engineNeedsKey());
}
function renderEngines() {
  const box = $("#engines");
  const fields = $("#engine-fields");
  if (!box || !fields) return;
  if (studioEngine()?.id === "pack") {
    box.textContent = studioEngine().name;
    fields.replaceChildren();
    $("#ai-setup-banner")?.classList.add("hidden");
    return;
  }
  box.innerHTML = ENGINES.map((e) => `
    <label class="engine ${cfg.engine === e.id ? "active" : ""}">
      <input type="radio" name="engine" value="${e.id}" ${cfg.engine === e.id ? "checked" : ""}>
      <div><b>${esc(e.name)}</b><span class="badge">${esc(e.note)}</span></div>
    </label>`).join("");
  $$("#engines input").forEach((r) => bindOnce(r, "change", () => { cfg.engine = r.value; renderEngines(); updateGlance(); save(false); }));
  // The one thing a service needs is the key (or, for a custom one, its address). The base URL and
  // model stay one click away instead of filling the page with optional fields.
  const spec = ENGINE_FIELDS[cfg.engine] || [];
  const primary = spec.filter(([key]) => !ADVANCED_ENGINE_KEYS.has(key));
  const advanced = spec.filter(([key]) => ADVANCED_ENGINE_KEYS.has(key));
  const engineField = ([key, label, type]) => `
    <div class="field"><label for="field-${key}">${esc(label)}</label><input type="${type}" id="field-${key}" spellcheck="false" autocomplete="off" value="${esc(cfg[key] || "")}"></div>`;
  fields.innerHTML = `<div class="form">${primary.map(engineField).join("")}</div>
    ${advanced.length ? `<details class="engine-advanced"><summary>${t("تنظیمات پیشرفته")}</summary><div class="form">${advanced.map(engineField).join("")}</div></details>` : ""}
    ${cfg.engine === "custom" ? `<p class="muted small">${t("فقط سرویس‌های سازگار با OpenAI پشتیبانی می‌شوند. آدرس باید HTTPS باشد یا روی همین رایانه اجرا شود.")}</p>` : ""}
    <div class="test-tr-box">
      <div class="row"><input type="text" id="test-tr-in" dir="ltr" value="Hey, back off, man!" placeholder="English test line..." class="grow"><button type="button" class="btn" id="test-tr-btn">${t("آزمایش ترجمه")}</button></div>
      <div id="test-tr-out" class="test-tr-out muted small"></div>
    </div>`;
  for (const [key] of (ENGINE_FIELDS[cfg.engine] || [])) {
    bindOnce($(`#field-${key}`), "input", (e) => { const v = e.target.value.trim(); markSecret(key, v); cfg[key] = v; save(false); });
  }
  bindOnce($("#test-tr-btn"), "click", async () => {
    const out = $("#test-tr-out");
    const btn = $("#test-tr-btn");
    if (!out || !btn) return;
    btn.disabled = true;
    out.className = "test-tr-out muted small";
    out.textContent = t("در حال ترجمه...");
    try {
      await persistConfig();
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

const PROFILE_PRESETS = {
  "subtitle-only": [{ id: "subtitles", name: "زیرنویس", x: 0.05, y: 0.72, w: 0.9, h: 0.24 }],
  "multi-region": [
    { id: "subtitles", name: "زیرنویس", x: 0.05, y: 0.72, w: 0.9, h: 0.24 },
    { id: "dialogue", name: "دیالوگ", x: 0.05, y: 0.45, w: 0.9, h: 0.2 }
  ],
  "full-screen": [{ id: "screen", name: "تمام صفحه", x: 0, y: 0, w: 1, h: 1 }]
};

function gameProfiles(gameId) {
  if (gameId === "gta6") {
    // Keep old copies in storage, but never offer them as official game modes.
    return ["gta6", "data:gta6:gta6"].map(id => cfg.builtins.find(p => p.id === id)).filter(Boolean);
  }
  return allProfiles().filter((profile) => (profile.game || (gameId === "gta6" ? "gta6" : "")) === gameId);
}

function profileLabel(p) {
  const en = cfg.ui_lang === "en";
  if (p.id === "gta6") return en ? "Default" : "پیش‌فرض";
  if (p.id === "data:gta6:gta6") return en ? "Grand Theft Auto VI — Select regions" : "Grand Theft Auto VI — انتخاب ناحیه‌ها";
  return p.name || p.id;
}

function chooseProfile(id) {
  useProfile(id);
  if (id === "data:gta6:gta6" && !roiMode() && cfg.areas.some(a=>a.id.startsWith("roi_game-"))) {
    setRegionMode("combined");
  }
}

function ensureGameProfile(gameId, preset = "subtitle-only") {
  let profile = gameProfiles(gameId)[0];
  if (profile) return profile;
  const id = `${gameId}-${preset}`;
  profile = {
    id, game: gameId, name: `${gameId} — ${preset}`, areas: clone(PROFILE_PRESETS[preset] || PROFILE_PRESETS["subtitle-only"]),
    style: clone(STYLE_DEFAULT), pages: clone(PROFILE_OPTS_DEFAULT), timing: {},
    fx: {}, official: false, preset
  };
  cfg.profiles.push(profile);
  return profile;
}

function areaTitle(a) {
  const raw = a.name || a.id;
  const [fa,en] = raw.split("|");
  if (cfg.ui_lang === "en") return en || fa;
  return ({Subtitles:"زیرنویس", "Instructions (top left)":"راهنمای بالا سمت چپ",
    "Instructions (bottom)":"راهنمای پایین تصویر", "Full screen":"کل تصویر"})[fa] || fa;
}

function profileEditorHtml() {
  const gameId = selectedGameId || games[0]?.id || "gta6";
  const profiles = gameProfiles(gameId);
  const active = profiles.find((p) => p.id === cfg.profile) || profiles.find(p => p.id === "data:gta6:gta6") || profiles[0] || ensureGameProfile(gameId);
  if (active && cfg.profile !== active.id) chooseProfile(active.id);
  const gameOptions = games.map((g) => `<option value="${esc(g.id)}" ${g.id === gameId ? "selected" : ""}>${esc(g.name || g.id)}</option>`).join("");
  const profileOptions = gameProfiles(gameId).map((p) => `<option value="${esc(p.id)}" ${p.id === cfg.profile ? "selected" : ""}>${esc(profileLabel(p))}</option>`).join("");
  const areas = cfg.areas || [];
  const en = cfg.ui_lang === "en";
  const atlas = areas.some(a=>a.id.startsWith("roi_"));
  const mode = roiMode();
  const hidden = a => atlas && !(mode ? inScene(a,mode) : a.id==="screen");
  return `
    <section class="profile-editor card ${atlas?"sub-atlas":""}" aria-labelledby="profile-editor-title">
      <div class="section-title-row"><h3 id="profile-editor-title">${en?"Translation regions":"ناحیه‌های ترجمه"}</h3>
        ${atlas ? select("sub-scene",[[ "",en?"Full screen":"کل تصویر"],...Object.entries(roiScenes)
          .filter(([id])=>areas.some(a=>inScene(a,id))).map(([id,n])=>[id,n[en?1:0]])],mode) : ""}
      </div>
      <details class="sub-more" open><summary>${en?"Game and profile":"بازی و پروفایل"}</summary>
      <div class="row profile-toolbar profile-selectors">
        <label class="field grow"><span>بازی</span><select id="profile-game">${gameOptions}</select></label>
        <label class="field grow"><span>پروفایل</span><select id="profile-choice">${profileOptions}</select></label>
      </div>
      <div class="profile-modebar">
        <div class="row profile-toolbar profile-presets">
        <button type="button" class="btn profile-preset" data-preset="subtitle-only">${en?"Subtitles only":"فقط زیرنویس"}</button>
        <button type="button" class="btn profile-preset" data-preset="multi-region">${en?"Multiple regions":"چند ناحیه"}</button>
        <button type="button" class="btn profile-preset" data-preset="full-screen">${en?"Full screen":"کل تصویر"}</button>
        ${gameId==="gta6" ? "" : '<button type="button" class="btn" id="profile-duplicate">کپی پروفایل</button>'}
        <button type="button" class="btn" id="profile-reset">بازنشانی رسمی</button>
        <button type="button" class="btn" id="profile-export">خروجی</button>
        ${gameId==="gta6" ? "" : '<button type="button" class="btn" id="profile-import">ورودی</button>'}
        </div>
      </div>
      </details>
      <details class="sub-more" id="sub-canvas"><summary>${en?"Adjust on screen":"تنظیم روی تصویر"}</summary>
      <div class="profile-preview" id="profile-preview" role="application" aria-label="پیش‌نمایش ویرایش منطقه">
        <div class="profile-preview-empty">پیش‌نمایش تصویر جاری؛ برای رسم، داخل کادر بکشید.</div>
        ${areas.map((a, i) => hidden(a) ? "" : `<button type="button" class="profile-region ${a.enabled === false ? "disabled" : ""}" data-region="${i}"><span>${esc(areaTitle(a))}</span><i class="profile-resize-handle" aria-hidden="true"></i></button>`).join("")}
      </div>
      </details>
      <div class="profile-areas" id="profile-areas" ${atlas&&!mode?"hidden":""}>
        ${areas.map((a, i) => hidden(a) ? "" : `
          ${mode==="combined" && sceneName(a)!==sceneName(areas[i-1]) ? `<h4 class="roi-group">${esc(sceneName(a))}</h4>` : ""}
          <div class="profile-area-row" data-area-index="${i}" data-area-id="${esc(a.id || `area-${i + 1}`)}">
            <label class="sub-toggle">
              <input class="profile-area-enabled" type="checkbox" role="switch" ${a.enabled !== false ? "checked" : ""}>
              <svg viewBox="0 0 100 56" aria-hidden="true"><rect x="2" y="2" width="96" height="52" rx="7" fill="none" stroke="currentColor" stroke-width="4"/>
                <rect class="sub-zone" x="${a.x*90+5}" y="${a.y*46+5}" width="${a.w*90}" height="${a.h*46}" rx="2" fill="currentColor"/></svg>
              <span>${esc(areaTitle(a))}</span>
            </label>
            <button type="button" class="sub-edit" aria-expanded="false" aria-controls="sub-edit-${i}">${en?"Edit":"ویرایش"}</button>
            <div class="sub-fields" id="sub-edit-${i}" hidden>
            <label>${en?"Name":"نام ناحیه"}<input class="profile-area-name" value="${esc(a.name || a.id)}"></label>
            ${["x", "y", "w", "h"].map((key,j) => `<label>${(en?["Left","Top","Width","Height"]:["چپ","بالا","عرض","ارتفاع"])[j]}<input class="profile-area-${key}" type="number" min="0" max="1" step="0.001" value="${num(a[key], 0)}"></label>`).join("")}
            <button type="button" class="link profile-area-remove" ${areas.length <= 1 ? "disabled" : ""}>حذف</button>
            </div>
          </div>`).join("")}
      </div>
      <div class="row profile-actions">
        <button type="button" class="btn" id="profile-add-area">افزودن ناحیه</button>
        <button type="button" class="primary" id="profile-save">ذخیرهٔ پروفایل</button>
      </div>
    </section>`;
}

function profileAreaValues(root) {
  const areas = clone(cfg.areas);
  for (const row of root.querySelectorAll(".profile-area-row")) {
    const i = Number(row.dataset.areaIndex);
    areas[i] = {
    ...areas[i],
    id: String(row.dataset.areaId || `area-${i + 1}`).toLowerCase().replace(/[^a-z0-9_-]+/g, "-") || `area-${i + 1}`,
    name: row.querySelector(".profile-area-name")?.value || `ناحیه ${i + 1}`,
    enabled: !!row.querySelector(".profile-area-enabled")?.checked,
    x: num(row.querySelector(".profile-area-x")?.value, 0),
    y: num(row.querySelector(".profile-area-y")?.value, 0),
    w: num(row.querySelector(".profile-area-w")?.value, 0.3),
    h: num(row.querySelector(".profile-area-h")?.value, 0.1),
    ...(cfg.areas.find((area) => area.id === row.dataset.areaId && area.centered_only !== undefined)
      ? { centered_only: !!cfg.areas.find((area) => area.id === row.dataset.areaId).centered_only }
      : {}),
    ...(cfg.areas.find((area) => area.id === row.dataset.areaId && area.needs_box !== undefined)
      ? { needs_box: !!cfg.areas.find((area) => area.id === row.dataset.areaId).needs_box }
      : {})
    };
  }
  return areas;
}

function validProfileAreas(areas) {
  const ids = new Set();
  return areas.length > 0 && areas.every((a) =>
    typeof a.id === "string" && /^[a-z0-9_-]{1,64}$/.test(a.id) && !ids.has(a.id) && ids.add(a.id) &&
    Number.isFinite(a.x) && Number.isFinite(a.y) && Number.isFinite(a.w) && Number.isFinite(a.h) &&
    a.x >= 0 && a.y >= 0 && a.w > 0 && a.h > 0 && a.x + a.w <= 1 && a.y + a.h <= 1);
}
function nextAreaId(areas) {
  const used = new Set(areas.map((area) => area.id));
  let number = areas.length + 1;
  while (used.has(`area-${number}`)) number += 1;
  return `area-${number}`;
}

function bindProfileEditor(root) {
  const scene = $("#sub-scene");
  if (scene) {
    scene.setAttribute("aria-labelledby","profile-editor-title");
    scene.onchange = () => { setRegionMode(scene.value); renderSubtitle(root); };
  }
  for (const row of root.querySelectorAll(".profile-area-row")) {
    const index = Number(row.dataset.areaIndex);
    const toggle = row.querySelector(".profile-area-enabled");
    const edit = row.querySelector(".sub-edit");
    const fields = row.querySelector(".sub-fields");
    edit.onclick = () => {
      fields.hidden = !fields.hidden;
      edit.setAttribute("aria-expanded",String(!fields.hidden));
      edit.textContent = fields.hidden ? (cfg.ui_lang==="en"?"Edit":"ویرایش") : (cfg.ui_lang==="en"?"Close":"بستن");
    };
    toggle.onchange = () => {
      const a=cfg.areas[index];
      if (scene) setRegionMode(scene.value,{[a.id]:toggle.checked});
      else {
        a.enabled=toggle.checked;
        cfg.shown ||= {};
        const prefs=cfg.shown[cfg.profile] ||= {areas:{},pages:{}};
        prefs.areas[a.id]=toggle.checked;
        save(false);
      }
      root.querySelector(`[data-region="${index}"]`)?.classList.toggle("disabled",!toggle.checked);
    };
    fields.oninput = () => {
      const areas=profileAreaValues(root);
      if (!validProfileAreas(areas)) return;
      cfg.areas=areas;
      row.querySelector(".sub-toggle span").textContent=areaTitle(areas[index]);
      root.querySelector(`[data-region="${index}"] span`)?.replaceChildren(areaTitle(areas[index]));
      $("#sub-canvas").dispatchEvent(new Event("toggle"));
    };
  }
  const game = $("#profile-game");
  const choice = $("#profile-choice");
  game?.addEventListener("change", () => {
    selectedGameId = game.value;
    const p = ensureGameProfile(selectedGameId);
    useProfile(p.id);
    renderSubtitle(root);
  });
  choice?.addEventListener("change", () => { chooseProfile(choice.value); renderSubtitle(root); });
  $$(".profile-preset").forEach((button) => button.addEventListener("click", () => {
    const preset = button.dataset.preset;
    if (!scene && selectedGameId === "gta6" && gameProfiles("gta6").some(p => p.id === "data:gta6:gta6")) {
      useProfile("data:gta6:gta6");
    }
    if (scene || cfg.areas.some(a=>a.id.startsWith("roi_"))) {
      if (preset==="multi-region") {
        setRegionMode("combined");
        renderSubtitle(root);
        return;
      }
      const mode = preset==="full-screen" ? "" : "game";
      const changes = Object.fromEntries(cfg.areas.filter(a=>a.id.startsWith("roi_game-")).map(a=>[a.id,
        preset==="subtitle-only" ? a.id==="roi_game-subtitle" : !["roi_game-map_ignore","roi_game-status"].includes(a.id)]));
      setRegionMode(mode,changes);
      renderSubtitle(root);
      return;
    }
    cfg.areas = clone(PROFILE_PRESETS[preset]).map((a) => ({ ...AREA_DEFAULT, ...a }));
    const p = activeProfile();
    if (p) p.preset = preset;
    save(false);
    renderSubtitle(root);
  }));
  $("#profile-add-area")?.addEventListener("click", () => {
    const id = nextAreaId(cfg.areas);
    cfg.areas.push({ ...AREA_DEFAULT, id, name: `ناحیه ${id.slice(5)}` });
    renderSubtitle(root);
  });
  $$(".profile-area-remove").forEach((button) => button.addEventListener("click", () => {
    const row = button.closest(".profile-area-row");
    const index = Number(row?.dataset.areaIndex);
    if (Number.isInteger(index)) { cfg.areas.splice(index, 1); renderSubtitle(root); }
  }));
  const preview = $("#profile-preview");
  if (preview) {
    // Use a captured frame, not cover artwork, as the OCR reference.
    const frame = $("#frame");
    const hasFrame = !!(frame?.getAttribute("src") && frame.naturalWidth && frame.naturalHeight && !frame.hidden);
    const label = preview.querySelector(".profile-preview-empty");
    if (hasFrame) {
      preview.style.backgroundImage = `url("${frame.src}")`;
      if (label) label.textContent = "قاب مرجع تصویر دریافتی؛ برای رسم داخل کادر بکشید.";
    } else if (label) {
      label.textContent = "تصویر زنده در دسترس نیست؛ قاب نمونه برای تنظیم ناحیه";
    }
    let gesture = null;
    const imageRect = () => {
      const bounds = preview.getBoundingClientRect();
      const sourceWidth = (hasFrame && Number(frame.naturalWidth)) || frameSize.w || 16;
      const sourceHeight = (hasFrame && Number(frame.naturalHeight)) || frameSize.h || 9;
      const scale = Math.min(bounds.width / sourceWidth, bounds.height / sourceHeight);
      const width = sourceWidth * scale, height = sourceHeight * scale;
      return { bounds, left: (bounds.width - width) / 2, top: (bounds.height - height) / 2, width, height };
    };
    const positionRegions = () => {
      const rect = imageRect();
      preview.querySelectorAll(".profile-region").forEach((box) => {
        const area = cfg.areas[Number(box.dataset.region)];
        if (!area) return;
        Object.assign(box.style, {
          left: `${rect.left + area.x * rect.width}px`, top: `${rect.top + area.y * rect.height}px`,
          width: `${area.w * rect.width}px`, height: `${area.h * rect.height}px`
        });
      });
    };
    $("#sub-canvas").ontoggle = positionRegions;
    positionRegions();
    const point = (event) => {
      const rect = imageRect();
      return {
        x: Math.max(0, Math.min(1, (event.clientX - rect.bounds.left - rect.left) / rect.width)),
        y: Math.max(0, Math.min(1, (event.clientY - rect.bounds.top - rect.top) / rect.height))
      };
    };
    preview.addEventListener("pointerdown", (event) => {
      const region = event.target.closest(".profile-region");
      if (region) {
        const index = Number(region.dataset.region);
        const area = cfg.areas[index];
        if (!area) return;
        gesture = { mode: event.shiftKey || event.target.closest(".profile-resize-handle") ? "resize" : "move", index, start: point(event), area: clone(area) };
        region.setPointerCapture?.(event.pointerId);
        event.preventDefault();
        return;
      }
      if (event.target !== preview) return;
      gesture = { mode: "draw", start: point(event), current: point(event) };
      event.preventDefault();
    });
    preview.addEventListener("pointermove", (event) => {
      if (!gesture) return;
      const current = point(event);
      if (gesture.mode === "draw") {
        gesture.current = current;
        const a = gesture.start, b = current;
        let draft = preview.querySelector(".profile-draft");
        if (!draft) {
          draft = document.createElement("i");
          draft.className = "profile-draft";
          preview.appendChild(draft);
        }
        Object.assign(draft.style, {
          left: `${imageRect().left + Math.min(a.x, b.x) * imageRect().width}px`,
          top: `${imageRect().top + Math.min(a.y, b.y) * imageRect().height}px`,
          width: `${Math.abs(a.x - b.x) * imageRect().width}px`,
          height: `${Math.abs(a.y - b.y) * imageRect().height}px`
        });
        return;
      }
      const dx = current.x - gesture.start.x;
      const dy = current.y - gesture.start.y;
      const area = cfg.areas[gesture.index];
      if (!area) return;
      if (gesture.mode === "move") {
        area.x = Math.max(0, Math.min(1 - area.w, gesture.area.x + dx));
        area.y = Math.max(0, Math.min(1 - area.h, gesture.area.y + dy));
      } else {
        area.w = Math.max(0.01, Math.min(1 - area.x, gesture.area.w + dx));
        area.h = Math.max(0.01, Math.min(1 - area.y, gesture.area.h + dy));
      }
      const box = preview.querySelector(`[data-region="${gesture.index}"]`);
      if (box) {
        const rect = imageRect();
        Object.assign(box.style, {
          left: `${rect.left + area.x * rect.width}px`, top: `${rect.top + area.y * rect.height}px`,
          width: `${area.w * rect.width}px`, height: `${area.h * rect.height}px`
        });
      }
    });
    preview.addEventListener("pointerup", () => {
      if (!gesture) return;
      if (gesture.mode === "draw") {
        const a = gesture.start, b = gesture.current || a;
        const id = nextAreaId(cfg.areas);
        const area = { ...AREA_DEFAULT, id, name: `ناحیه ${id.slice(5)}`, x: Math.min(a.x, b.x), y: Math.min(a.y, b.y), w: Math.abs(a.x - b.x), h: Math.abs(a.y - b.y) };
        if (area.w >= 0.01 && area.h >= 0.01) { cfg.areas.push(area); renderSubtitle(root); }
        preview.querySelector(".profile-draft")?.remove();
      } else {
        const a = cfg.areas[gesture.index];
        const row = root.querySelector(`[data-area-index="${gesture.index}"]`);
        for (const key of ["x","y","w","h"]) row.querySelector(`.profile-area-${key}`).value = a[key];
        row.querySelector(".sub-zone").setAttribute("x",a.x*90+5);
        row.querySelector(".sub-zone").setAttribute("y",a.y*46+5);
        row.querySelector(".sub-zone").setAttribute("width",a.w*90);
        row.querySelector(".sub-zone").setAttribute("height",a.h*46);
        syncProfile();
        save(false);
      }
      gesture = null;
    });
    preview.addEventListener("pointercancel", () => { preview.querySelector(".profile-draft")?.remove(); gesture = null; });
    const observer = new ResizeObserver(() => {
      if (!preview.isConnected) observer.disconnect();
      else if (preview.clientWidth) positionRegions();
    });
    observer.observe(preview);
  }
  $("#profile-save")?.addEventListener("click", () => {
    const areas = profileAreaValues(root);
    if (!validProfileAreas(areas)) { toast("مختصات ناحیه باید بین صفر و یک و داخل قاب باشند."); return; }
    cfg.areas = areas.map((a) => ({ ...AREA_DEFAULT, ...a }));
    syncProfile();
    save(false);
    toast("پروفایل مستقل بازی ذخیره و فعال شد.");
    renderSubtitle(root);
  });
  $("#profile-duplicate")?.addEventListener("click", () => {
    const p = activeProfile();
    if (!p) return;
    const copy = clone(p);
    copy.id = `${p.id}-copy-${Date.now().toString(36)}`;
    copy.name = `${p.name || p.id} — کپی`;
    copy.game = selectedGameId;
    copy.official = false;
    cfg.profiles.push(copy);
    useProfile(copy.id);
    renderSubtitle(root);
  });
  $("#profile-reset")?.addEventListener("click", async () => {
    const p = activeProfile();
    if (!p || !window.confirm("پروفایل فعلی با نسخهٔ رسمی جایگزین شود؟")) return;
    const official = isBuiltin(p) ? p : gameProfiles(selectedGameId).find((candidate) => candidate.official || isBuiltin(candidate));
    if (!official) { toast("پروفایل رسمی این بازی پیدا نشد."); return; }
    cfg.areas = clone(official.areas).map((a) => ({ ...AREA_DEFAULT, ...a }));
    cfg.style = { ...STYLE_DEFAULT, ...(official.style || {}) };
    cfg.profile_opts = { ...PROFILE_OPTS_DEFAULT, ...(official.pages || {}) };
    syncProfile();
    try { await persistConfig(); toast("پروفایل رسمی بازیابی شد."); renderSubtitle(root); }
    catch (error) { toast(`ذخیره انجام نشد: ${error}`); }
  });
  $("#profile-export")?.addEventListener("click", () => {
    const p = activeProfile();
    const data = JSON.stringify({
      schema: "lingoplay-profile-v1", schema_version: 1, game_id: selectedGameId,
      profile_id: p?.id || `${selectedGameId}-custom`, profile_version: p?.profile_version || "1.0.0",
      display_name: p?.name || "Custom profile", official: false, preset: p?.preset || "custom",
      areas: profileAreaValues(root), style: clone(cfg.style), timing: clone(p?.timing || {}),
      effects: clone(cfg.fx_view), user_overrides: true
    }, null, 2);
    const url = URL.createObjectURL(new Blob([data], { type: "application/json" }));
    const a = document.createElement("a"); a.href = url; a.download = `${selectedGameId}-profile.json`; a.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  });
  $("#profile-import")?.addEventListener("click", () => {
    const input = document.createElement("input"); input.type = "file"; input.accept = ".json,application/json";
    input.onchange = () => {
      const file = input.files?.[0]; if (!file) return;
      const reader = new FileReader();
      reader.onload = () => {
        try {
          const value = JSON.parse(String(reader.result));
           if (file.size > 512 * 1024 || value.schema !== "lingoplay-profile-v1" || value.schema_version !== 1) throw new Error("فایل پروفایل نامعتبر یا بیش از حد بزرگ است.");
           const profile = value.profile || { ...value, game: value.game_id, id: value.profile_id, name: value.display_name, profile_version: value.profile_version };
           if (profile.game && profile.game !== selectedGameId || value.game_id && value.game_id !== selectedGameId || !Array.isArray(profile.areas) || profile.areas.length > 64) throw new Error("پروفایل متعلق به این بازی نیست.");
          if (!validProfileAreas(profile.areas)) throw new Error("مختصات پروفایل معتبر نیست.");
          profile.id = `${selectedGameId}-import-${Date.now().toString(36)}`;
          profile.game = selectedGameId; profile.official = false;
           cfg.profiles.push({
             ...profile,
             style: value.style || profile.style,
             timing: value.timing || profile.timing,
             fx: value.effects || profile.fx,
             areas: profile.areas.map((a) => ({ ...AREA_DEFAULT, ...a }))
           });
          useProfile(profile.id); renderSubtitle(root); toast("پروفایل وارد شد.");
        } catch (error) { toast(`خطا: ${error}`); }
      };
      reader.readAsText(file);
    };
    input.click();
  });
}

function renderSubtitle(root) {
  const en = cfg.ui_lang==="en";
  const editor = profileEditorHtml();
  root.innerHTML = `
    <div class="sub-look">
    <div class="sub-controls">
      <div class="sub-pickers">
        ${field(en?"Persian font":"فونت فارسی",`<select id="qb-font">${fontOptions()}</select>`)}
        ${field(en?"Color":"رنگ متن",`<input type="color" id="subtitleColor" value="${esc(cfg.style.text_color)}">`)}
      </div>
      ${range("qb-size", num(cfg.style.font_size, 26), 10, 96, 1, en?"Text size":"اندازهٔ متن")}
      ${range("qb-opacity", Math.round(num(cfg.style.bg_opacity, 0.65) * 100), 0, 100, 5, en?"Background opacity":"تیرگی پس‌زمینه")}
    </div>
    ${eliteScene}
    </div>
    ${editor}
    <details class="sub-more" ${roiMode()||cfg.areas.some(a=>a.id.startsWith("roi_"))?"hidden":""}>
    <summary>${en?"Fine-tune subtitle position":"تنظیم دقیق جای زیرنویس"}</summary>
    <p class="muted small">${t("اگر متن بازی در کادر پیش‌فرض نیست، جای آن را با درصد تنظیم کنید.")}</p>
    <div class="row" style="grid-template-columns:repeat(4,minmax(0,1fr));gap:8px">
      <label class="muted" style="font-size:11px">${t("چپ ٪")}<input type="number" id="sub-x" min="0" max="99" style="width:100%"></label>
      <label class="muted" style="font-size:11px">${t("بالا ٪")}<input type="number" id="sub-y" min="0" max="99" style="width:100%"></label>
      <label class="muted" style="font-size:11px">${t("عرض ٪")}<input type="number" id="sub-w" min="2" max="100" style="width:100%"></label>
      <label class="muted" style="font-size:11px">${t("ارتفاع ٪")}<input type="number" id="sub-h" min="2" max="100" style="width:100%"></label>
    </div>
    <div class="row"><button id="sub-apply" class="btn" type="button">${t("اعمال ناحیه")}</button><button id="sub-full" class="link" type="button">تمام صفحه</button><button id="sub-bottom" class="link" type="button">پایین صفحه</button><button id="sub-reset" class="link" type="button">${t("پیش‌فرض")}</button></div>
    </details>
    <details class="sub-more"><summary>${en?"Display options":"گزینه‌های نمایش"}</summary>
    <div class="form switch-grid">
      ${switchRow("overlays_enabled", "نمایش اورلی", cfg.overlays_enabled)}
      ${switchRow("cover_english", "پوشاندن متن انگلیسی", cfg.cover_english)}
      ${switchRow("live_translations", "ترجمهٔ زنده", cfg.live_translations)}
      ${switchRow("preview-on", "پیشنمایش تصویر", previewOn)}
    </div></details>`;
  bindOnce($("#qb-size"), "input", (e) => { cfg.style.font_size = Number(e.target.value); $("#qb-size-val").textContent = e.target.value; save(false); });
  bindOnce($("#qb-opacity"), "input", (e) => { cfg.style.bg_opacity = Number(e.target.value) / 100; $("#qb-opacity-val").textContent = e.target.value; save(false); });
  // The selected font: shown in its own face with a live Persian sample.
  const qf = $("#qb-font");
  const subtitleSamples = ["هنوز مأموریت تموم نشده.", "کنار ماشین منتظرم بمون.", "رسیدیم!", "از اینجا بپیچ چپ.\nبعد از پل نگه دار."];
  let sampleIndex = 0;
  const nextSample = document.createElement("button");
  nextSample.type = "button";
  nextSample.className = "next-subtitle-sample";
  nextSample.textContent = en ? "Next sample" : "نمونهٔ بعدی";
  nextSample.onclick = () => {
    sampleIndex = (sampleIndex + 1) % subtitleSamples.length;
    paintFont();
  };
  root.querySelector("#elite-scene").append(nextSample);
  const paintFont = () => {
    const f = PERSIAN_FONTS.find((x) => x.family === qf.value);
    const family = f ? f.family : qf.value;
    const sampleText = subtitleSamples[sampleIndex];
    qf.style.fontFamily = `'${family}'`;
    const sample = root.querySelector("#elite-sub");
    sample.textContent = sampleText;
    sample.style.fontFamily = `'${family}'`;
    sample.style.fontSize = `${cfg.style.font_size}px`;
    sample.style.color = cfg.style.text_color;
    sample.style.backgroundColor = `color-mix(in srgb, ${cfg.style.bg_color} ${cfg.style.bg_opacity*100}%, transparent)`;
  };
  $("#subtitleColor").oninput = e => { cfg.style.text_color = e.target.value; save(); };
  root.oninput = paintFont;
  if (qf) {
    qf.value = cfg.style.font_family || "Vazirmatn";
    if (!qf.value) qf.value = "Vazirmatn";
    paintFont();
    qf.onchange = (e) => { cfg.style.font_family = e.target.value; save(); paintFont(); };
  }
  // The region belongs to the active profile's `subtitles` area: the same box the profile editor
  // drags. There is no second crop to drift out of sync with it.
  const subArea = (cfg.areas || []).find((a) => a.id === "subtitles") || (cfg.areas || [])[0];
  const sc = subArea ? [subArea.x, subArea.y, subArea.w, subArea.h] : [0.05, 0.72, 0.9, 0.24];
  const setSub = (id, v) => { const el = $("#sub-" + id); if (el) el.value = Math.round(v * 100); };
  setSub("x", sc[0]); setSub("y", sc[1]); setSub("w", sc[2]); setSub("h", sc[3]);
  const applyRegion = (x, y, w, h, extra = {}, message) => {
    if (!subArea) return;
    Object.assign(subArea, { x, y, w, h, ...extra });
    cfg.subtitles_crop = null;
    save();
    if (message) toast(message);
    renderSubtitle(root);
  };
  $("#sub-apply")?.addEventListener("click", () => {
    const n = (id) => Math.max(0, Math.min(100, Number($("#sub-" + id)?.value) || 0));
    applyRegion(n("x") / 100, n("y") / 100, Math.max(2, n("w")) / 100, Math.max(2, n("h")) / 100, {}, t("ناحیهٔ زیرنویس ذخیره شد."));
  });
  const wholeScreen = { centered_only: false, placement: "custom", background: "none", out_x: 0.05, out_y: 0.70, out_w: 0.9, out_h: 0.26, out_valign: "bottom", out_halign: "center" };
  $("#sub-reset")?.addEventListener("click", () => applyRegion(0.05, 0.72, 0.9, 0.24));
  $("#sub-full")?.addEventListener("click", () => applyRegion(0, 0, 1, 1, wholeScreen, "کل صفحه خوانده می‌شود."));
  $("#sub-bottom")?.addEventListener("click", () => applyRegion(0.05, 0.6, 0.9, 0.37, {}, "نیمهٔ پایین صفحه خوانده می‌شود."));
  bindSwitches();
  bindProfileEditor(root);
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
  const label = `${fpsLive ? fpsValue : 0} FPS`;
  const pv = $("#imgPreviewFps");
  if (pv) pv.textContent = label;
  if (show) b.textContent = label;
  const info = $("#source-capture-info");
  if (info && frameSize.w) info.textContent = `${toFaDigits(frameSize.w)}×${toFaDigits(frameSize.h)} · ${label}`;
}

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
    <div id="overlay-part" class="part-row"><div class="grow"><b>${t("بخشی از پنجره")}</b> <span class="muted small">${cfg.overlay_crop ? t("انتخاب شده") : t("همهٔ پنجره")}</span></div><button id="overlay-part-choose" class="btn">${t("انتخاب ناحیه")}</button><button id="overlay-part-clear" class="link">${t("همهٔ پنجره")}</button></div>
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
    $("#overlay-part")?.classList.remove("hidden");
    const label = $("#overlay-part .muted.small");
    if (label) label.textContent = t("انتخاب شده");
    save(false);
  });
  bindOnce($("#overlay-part-clear"), "click", () => {
    cfg.overlay_crop = null;
    $("#overlay-part")?.classList.remove("hidden");
    const label = $("#overlay-part .muted.small");
    if (label) label.textContent = t("همهٔ پنجره");
    save(false);
  });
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
  const used = studioEngine()?.id === "pack" ? "pack" : cfg.snap_service || cfg.engine;
  const eng = ENGINES.find((e) => e.id === used);
  const help = used === "gemini-image" ? t("مدل تصویری گوگل کل تصویر را بازمینویسد؛ ممکن است جزئیات کوچک تغییر کند.")
    : used === "azure-image" ? t("Azure تصویر را با ترجمه بازمینویسد و به endpoint و کلید مخصوص نیاز دارد.")
      : ["claude", "openai"].includes(used) ? t("تصویر و متن شناسیشده در یک درخواست به مدل فرستاده میشوند.")
        : t("هر متن جداگانه ترجمه و از حافظهٔ ترجمه استفاده میشود.");
  return `
    ${used === "pack" ? `<p>${packNotice()}</p>` : field("سرویس ترجمه", select("snap-service", [["", `${t("همان سرویس ترجمهٔ زنده")} (${eng?.name || used})`], ...ENGINES.map((e) => [e.id, e.name]), ["gemini-image", "Gemini (Nano Banana)"], ["azure-image", "ترجمهٔ تصویری Azure"]], cfg.snap_service || ""), help)}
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
    bindOnce($(`#${id}`), "input", (e) => { const v = e.target.value.trim(); markSecret(key, v); cfg[key] = v; save(false); });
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
let packSpeed = {};
let packOperationIds = {};
let packRows = [];
let packCatalogLoaded = false;

function fmtBytes(n) {
  const v = Number(n);
  if (!Number.isFinite(v) || v <= 0) return "—";
  if (v < 1024 * 1024) return `${Math.max(1, Math.round(v / 1024))} کیلوبایت`;
  return `${(v / (1024 * 1024)).toFixed(v >= 100 * 1024 * 1024 ? 0 : 1)} مگابایت`;
}

function packKey(game, lang) { return `${game}:${lang}`; }
const hasPackUpdate = p => p.signed && (p.installed || p.bundled) && !p.up_to_date;

function packStatusText(p) {
  if (hasPackUpdate(p)) return `به‌روزرسانی موجود · ${p.version}`;
  if (p.installed && p.up_to_date) return "نصب‌شده و به‌روز";
  if (p.installed) return "نصب‌شده";
  return p.signed ? "آمادهٔ دانلود" : "نصب نشده";
}

function packActionLabel(p) {
  if (hasPackUpdate(p)) return "به‌روزرسانی";
  if (p.installed || p.bundled) return "نصب‌شده";
  return p.signed ? "دانلود و نصب" : "بررسی دانلود";
}

async function installPack(game, lang) {
  const p = packRows.find(row => row.game === game && row.lang === lang);
  if (!p || packBusy.has(packKey(game, lang))) return;
  if (p.signed && !p.up_to_date) return downloadPack(game, lang);
  if (p.installed || p.bundled) return;
  // Metadata is enough to offer a catalog check, never to authorize a download.
  const key = packKey(game, lang);
  packBusy.add(key);
  renderCards();
  renderTranslationHub();
  try {
    await loadPackCatalog(true);
  } finally {
    packBusy.delete(key);
    renderCards();
    renderTranslationHub();
  }
  const fresh = packRows.find(row => row.game === game && row.lang === lang);
  if (fresh?.signed && !fresh.up_to_date) return downloadPack(game, lang);
  toast(t("دانلود بستهٔ امضاشده از GitHub فعلاً در دسترس نیست."));
}

function vaultActions(p) {
  if (!p) return "";
  const key = packKey(p.game, p.lang);
  if (packBusy.has(key)) return packProgress[key]
    ? `<button class="pv-btn" data-pack-action="cancel">لغو دانلود</button>`
    : `<button class="pv-btn" disabled>در حال پردازش…</button>`;
  const installed = p.installed || p.bundled;
  const install = !installed || hasPackUpdate(p)
    ? `<button class="pv-btn pv-gold" data-pack-action="install">${packActionLabel(p)}</button>` : "";
  const remove = installed
    ? `<button class="pv-btn pv-remove" data-pack-action="remove">حذف بسته</button>` : "";
  return install + remove;
}

function runVaultAction(action, p) {
  if (!p) return;
  if (action === "install") installPack(p.game, p.lang);
  if (action === "remove") removePack(p.game, p.lang);
  if (action === "cancel") cancelPack(p.game, p.lang);
}

let hubFilter = "all";

function vaultIcon(name) {
  return `<svg class="pv-ico" aria-hidden="true"><use href="#vault-${name}"/></svg>`;
}

function toggleTracked(id) {
  if (!trackedTitles.delete(id)) trackedTitles.add(id);
  try { localStorage.setItem("lingo.tracked", JSON.stringify([...trackedTitles])); }
  catch { toast("ذخیرهٔ فهرست پیگیری ممکن نشد"); }
}

function vaultEntries() {
  const entries = packRows.map(pack => {
    const game = games.find(g => !g.demo && g.id === pack.game);
    return {
      id: pack.game, key: packKey(pack.game, pack.lang), name: game?.name || pack.game,
      cover: game ? gameImage(game) : PLACEHOLDER_COVER, platforms: game?.platforms,
      lang: pack.lang, pack
    };
  });
  const published = new Set(packRows.map(p => p.game));
  roadmapGames.forEach((g, i) => {
    if (!published.has(g.id)) entries.push({
      id: g.id, key: `roadmap:${g.id}`, name: g.display_name, lang: "fa",
      cover: g.cover || roadmapArt(i), platforms: g.platforms, roadmap: g
    });
  });
  return entries;
}

function vaultCard(entry, index) {
  const {id, key, name, cover, platforms, lang, pack: p} = entry;
  const installed = p && (p.bundled || p.installed);
  const status = !p ? "هنوز منتشر نشده" : installed ? "✓ امضای معتبر" : p.signed ? "دانلود امضاشده از GitHub" : "دانلود امضاشده در دسترس نیست";
  const label = !p ? "COMING SOON" : installed ? "INSTALLED" : p.signed ? "AVAILABLE" : "NOT INSTALLED";
  const accent = ["#f07da5", "#e7bd72", "#bc8a99", "#f59761", "#89c8fc", "#8ce4c4", "#e9c381", "#b7a3ff"][index % 8];
  const busy = p && packBusy.has(key);
  const progress = busy && packProgress[key];
  const pct = progress?.total ? Math.min(100, 100 * progress.done / progress.total) : 0;
  return `<article class="pv-gamecard" data-key="${esc(key)}" ${p ? `data-pack="${esc(key)}"` : ""} style="--accent:${accent}">
    <div class="pv-art">
      <img src="${esc(cover)}" alt="" class="${id === "gta6" ? "pv-gta" : ""}">
      <div class="pv-shade"></div>
      <div class="pv-arttop">
        <span class="pv-flag ${installed ? "pv-installed" : ""}"><i></i>${esc(busy ? "در حال پردازش" : p ? packStatusText(p) : "به‌زودی")}</span>
        <button class="pv-watch" aria-label="پیگیری ${esc(name)}" aria-pressed="${trackedTitles.has(id)}">${vaultIcon("heart")}</button>
      </div>
      <div class="pv-artbottom"><span class="pv-code" dir="ltr">LP / ${String(index + 1).padStart(2, "0")}</span><span class="pv-artlabel">${label}</span></div>
    </div>
    <div class="pv-body">
      <h2 dir="ltr">${esc(name)}</h2>
      <p class="pv-subtitle">${esc(p ? p.label || p.lang : "ترجمهٔ فارسی • نقشهٔ راه")}</p>
      <div class="pv-platforms" dir="ltr">${platformChips(platforms)}</div>
      <div class="pv-metadata">
        <div><small>${cfg.ui_lang==="en"?"Translation version":"نسخهٔ ترجمه"}</small><b dir="ltr">${esc(p?.version || "—")}</b></div>
        <div><small>حجم</small><b>${esc(fmtBytes(p?.size || p?.local_size))}</b></div>
        <div><small>زبان</small><b>${esc(lang === "fa" ? "فارسی" : lang)}</b></div>
      </div>
      <div class="pv-status ${p && !p.signed && !installed ? "pv-warn" : ""}">${vaultIcon(p ? "shield" : "clock")}${status}</div>
      ${progress ? `<div class="hub-progress"><div style="width:${pct.toFixed(1)}%"></div></div><small class="pack-bytes">${esc(fmtBytes(progress.done))} / ${esc(fmtBytes(progress.total || p.size))}</small>` : ""}
      <div class="pv-controls">
        <button class="pv-details ${installed ? "pv-primary" : ""}" aria-haspopup="dialog">${vaultIcon(p ? "game" : "package")}<span>${!p ? "جزئیات انتشار" : !installed && !p.signed ? "جزئیات" : "جزئیات بسته"}</span>${vaultIcon("arrow")}</button>
        ${vaultActions(p)}
      </div>
    </div>
  </article>`;
}

function showVaultDetails(entry) {
  const dialog = $("#hubDialog");
  if (!entry) { dialog.close(); return; }
  const {key, name, pack: p, roadmap} = entry;
  dialog.dataset.key = key;
  $("#hubName").textContent = name;
  $("#hubHeading").textContent = p ? "جزئیات بسته" : "جزئیات انتشار";
  const line = (label, value) => `<div class="pv-modalrow"><span>${label}</span><b dir="auto">${esc(value || "—")}</b></div>`;
  const info = $("#hubInfo");
  info.innerHTML = line("وضعیت", p ? packStatusText(p) : "به‌زودی") + line("نسخه", p ? p.version : roadmap.edition);
  if (p) {
    info.insertAdjacentHTML("beforeend", line("حجم", fmtBytes(p.size || p.local_size)) +
      line("امضای دیجیتال", p.installed ? "معتبر" : p.signed ? "بررسی هنگام دانلود" : "—") +
      line("منبع", "GitHub") +
      `<div class="pv-actions">${vaultActions(p)}</div>`);
  } else {
    info.insertAdjacentHTML("beforeend", line("سبک", roadmapLocalized(roadmap.genre)) +
      `<p>${esc(roadmapLocalized(roadmap.note) || "تاریخ انتشار بستهٔ فارسی هنوز مشخص نشده است.")}</p>`);
  }
  if (!dialog.open) dialog.showModal();
}

function renderTranslationHub() {
  if (document.body.dataset.view !== "translation-hub") return;
  const entries = vaultEntries();
  const number = value => value == null ? "—" : String(value).padStart(2, "0");
  const installed = packRows.filter(p => p.installed || p.bundled).length;
  const updates = packRows.filter(hasPackUpdate).length;
  const pending = catalogRequest ? "در حال بررسی…" : "فهرست در دسترس نیست";
  $("#hubOverview").innerHTML = [
    ["package", "#f2bd58", "بستهٔ ثبت‌شده", packCatalogLoaded ? packRows.length : null, "در فهرست بسته‌ها"],
    ["check", "#79d9b8", "نصب‌شده", packCatalogLoaded ? installed : null, "در دسترس آفلاین"],
    ["refresh", "#b7a3ff", "به‌روزرسانی", packCatalogLoaded ? updates : null, "نسخه‌های جدید"],
    ["clock", "#78bce9", "به‌زودی", roadmapLoaded ? entries.length - packRows.length : null, "در نقشهٔ راه"]
  ].map(([glyph, color, label, value, note]) => `<div class="pv-stat" style="--a:${color}">
    <div class="pv-statIcon">${vaultIcon(glyph)}</div>
    <div><label>${label}</label><b>${number(value)}</b><small>${value == null ? pending : note}</small></div>
  </div>`).join("");
  const query = $("#hubSearch").value.trim().toLowerCase();
  const cards = [];
  entries.forEach((entry, index) => {
    const {id, name, lang, pack: p} = entry;
    if (hubFilter === "installed" && !p?.installed && !p?.bundled) return;
    if (hubFilter === "preview" && p) return;
    if (hubFilter === "updates" && (!p || !hasPackUpdate(p))) return;
    if (hubFilter === "watch" && !trackedTitles.has(id)) return;
    if (query && !`${id} ${name} ${lang} ${lang === "fa" ? "فارسی" : ""} ${p?.label || ""}`.toLowerCase().includes(query)) return;
    cards.push(vaultCard(entry, index));
  });
  $("#hubCount").textContent = number(cards.length);
  const waiting = !packCatalogLoaded && hubFilter !== "preview";
  $("#hubRows").innerHTML = cards.join("") || `<div class="pv-empty">${waiting ? pending : "عنوانی با این فیلتر پیدا نشد."}</div>`;
  const dialog = $("#hubDialog");
  if (dialog.open) showVaultDetails(entries.find(entry => entry.key === dialog.dataset.key));
}

function updateCatalogChip() {
  const dot = $("#catalogDot"), text = $("#catalogStatus");
  if (!text) return;
  const remoteSigned = packRows.some((p) => p.signed && !p.bundled);
  const any = packRows.some(p => p.installed || p.bundled || p.signed);
  text.textContent = !any ? t("کاتالوگ در دسترس نیست") : remoteSigned ? t("بستهٔ امضاشده موجود است") : t("فهرست محلی");
  if (dot) {
    dot.classList.toggle("on", any);
    dot.classList.toggle("off", !any);
  }
}

let publicTitles = [];
let catalogRequest;
let lastSync = 0;
function reconcileCatalog() {
  const previous = new Map(games.filter(g => g.catalogOnly).map(g => [g.id, g]));
  games = games.filter(g => !g.catalogOnly);
  const known = new Set(games.map(g => g.id));
  const titles = new Map(publicTitles.map(g => [g.game_id, g]));
  for (const p of packRows) {
    if (p.signed && !titles.has(p.game)) titles.set(p.game, { display_name: p.game });
  }
  for (const [id, title] of titles) {
    if (known.has(id)) continue;
    games.push({ id, name: title.display_name, platforms: title.platforms || [], catalogOnly: true,
      fav: !!previous.get(id)?.fav, translated: false });
  }
  if (!games.some(g => g.id === selectedGameId)) selectedGameId = games[0]?.id;
  updateCounts();
  updateRadar();
  renderTranslationHub();
  renderCards();
  renderHero();
}

async function syncCatalog() {
  if (catalogRequest) return catalogRequest;
  lastSync = Date.now();
  catalogRequest = Promise.allSettled([
    invoke("game_catalog").then(rows => {
      if (Array.isArray(rows)) { publicTitles = rows; reconcileCatalog(); }
    }),
    (async () => {
      if (!packCatalogLoaded) await loadPackCatalog(true, true);
      await loadPackCatalog(true);
    })()
  ]).finally(() => {
    catalogRequest = null;
    if (!packCatalogLoaded) renderTranslationHub();
  });
  return catalogRequest;
}

function refreshIfDue() {
  if (!document.hidden && Date.now() - lastSync >= 300000) syncCatalog();
}

let packSequence = 0;
const shippedKeys = new Set();
async function refreshInstalledPacks() {
  await loadPackCatalog(true, true);
  void loadPackCatalog(true);
}
async function loadPackCatalog(force = false, offline = false) {
  if (packCatalogLoaded && !force) return packRows;
  const sequence = ++packSequence;
  try {
    const list = await invoke("pack_catalog", { offline });
    if (sequence !== packSequence || !Array.isArray(list)) return packRows;
    // Missing shipped rows are local reinstall targets, never download authority.
    if (offline) {
      for (const p of list) {
        if (!p.installed || p.bundled) shippedKeys.add(packKey(p.game, p.lang));
      }
      for (const remote of packRows.filter(p => p.signed)) {
        const index = list.findIndex(p => p.game === remote.game && p.lang === remote.lang);
        const local = list[index];
        const merged = {...remote, installed: !!local?.installed, bundled: !!local?.bundled,
          local_size: local?.local_size || 0, up_to_date: !!local && remote.up_to_date};
        if (index < 0) list.push(merged);
        else list[index] = merged;
      }
    }
    packRows = list.filter(p => p.installed || p.bundled || p.signed || shippedKeys.has(packKey(p.game, p.lang)));
    packCatalogLoaded = true;
    updateCatalogChip();
    reconcileCatalog();
    if (roadmapGames.some(g => packRows.some(p => p.game === g.id)) || $(".release-open")) renderRoadmap();
  } catch (e) {
    // Keep whatever we already have; cards simply keep their current labels.
    if (!packRows.length) packRows = [];
    updateCatalogChip();
  }
  return packRows;
}

async function downloadPack(game, lang) {
  const key = packKey(game, lang);
  if (packBusy.has(key)) return;
  packBusy.add(key);
  delete packOperationIds[key];
  packProgress[key] = { done: 0, total: 0 };
  renderCards();
  renderTranslationHub();
  try {
    await invoke("download_game_pack", { game, lang });
    await refreshPackageProfiles();
    await loadGameAssets();
    toast(t("بستهٔ ترجمه نصب شد."));
  } catch (e) {
    toast(`${t("دانلود بسته ناموفق بود:")} ${e}`);
  } finally {
    packBusy.delete(key);
    delete packOperationIds[key];
    delete packProgress[key];
    delete packSpeed[key];
    await refreshInstalledPacks();
    renderCards();
    renderTranslationHub();
  }
}

async function cancelPack(game, lang) {
  try { await invoke("cancel_game_pack_download", { game, lang }); }
  catch (e) { toast(`${t("لغو دانلود ناموفق بود:")} ${e}`); }
}

async function removePack(game, lang) {
  const key = packKey(game, lang);
  const pack = packRows.find(p => p.game === game && p.lang === lang);
  const dialog = $("#packRemoval");
  if (!pack || packBusy.has(key) || dialog.open || !(pack.installed || pack.bundled)) return;
  $("#packRemovalGame").textContent = `${games.find(g => g.id === game)?.name || game} · ${lang}`;
  $("#packRemovalNote").textContent = [
    "فایل‌های این بستهٔ ترجمه از سیستم حذف می‌شوند.",
    "خود بازی، ذخیره‌های بازی و تنظیمات شما باقی می‌مانند.",
    "برای استفادهٔ دوباره باید بسته را از GitHub دانلود کنید."
  ].join(" ");
  dialog.returnValue = "";
  const confirmed = await new Promise(resolve => {
    dialog.addEventListener("close", () => resolve(dialog.returnValue === "remove"), {once:true});
    dialog.showModal();
  });
  if (!confirmed || packBusy.has(key)) return;
  packBusy.add(key);
  renderCards();
  renderTranslationHub();
  try {
    await invoke("remove_game_pack", { game, lang, includeBundled: !!pack.bundled });
    await refreshPackageProfiles();
    await loadGameAssets();
    toast(t("بستهٔ ترجمه از سیستم حذف شد."));
  } catch (e) {
    toast(`${t("حذف بسته ناموفق بود:")} ${e}`);
  } finally {
    packBusy.delete(key);
    delete packProgress[key];
    delete packSpeed[key];
    await refreshInstalledPacks();
    renderCards();
    renderTranslationHub();
  }
}

async function refreshPackageProfiles() {
  const current = await invoke("get_public_config");
  cfg.builtins = current.builtins;
  cfg.server_games = current.server_games;
  cfg.game_profiles = current.game_profiles;
  cfg.profile_rev = current.profile_rev;
  if (!allProfiles().some(p => p.id === cfg.profile)) useProfile(current.profile);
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
    <div class="support-intro"><span class="plus-kicker">COMMUNITY / SUPPORT</span><h3>پشتیبانی و گزارش باگ</h3>
    <p>اگر به مشکلی برخوردید یا پیشنهادی دارید، از این بخش به ما اطلاع دهید.</p></div>
    <div class="support-links">
      <article><span class="plus-kicker">01 / GITHUB</span><h4>مخزن رسمی</h4><p dir="ltr">ronhayes/lingoplay-ai</p><button class="btn" id="sup-repo">باز کردن مخزن ↗</button></article>
      <article><span class="plus-kicker">02 / BUG TRACKER</span><h4>گزارش باگ</h4><p>ثبت خطا و پیگیری مشکلات برنامه</p><div class="row"><button class="btn" id="sup-bug">ثبت باگ در GitHub ↗</button><button class="btn" id="sup-issues">مشکلات باز ↗</button></div></article>
      <article><span class="plus-kicker">03 / RELEASES</span><h4>نسخه‌ها</h4><p>نسخهٔ برنامه: <b dir="ltr" id="sup-version">…</b></p><button class="btn" id="sup-releases">صفحهٔ انتشارها ↗</button></article>
      <article class="telegram-card"><span class="plus-kicker">04 / TELEGRAM</span><h4>ارتباط مستقیم</h4><p>پیشنهاد بازی، گزارش باگ و پیشنهاد امکانات</p>
        <strong dir="ltr">@ACCI_DEV</strong><div class="row"><button class="btn" id="sup-telegram">تلگرام ↗</button><button class="btn" id="copyTelegram">کپی شناسه</button></div></article>
    </div><button class="btn" id="sup-copy">کپی اطلاعات برای گزارش</button><div id="sup-info" class="callout hidden small"></div>`;
  const link = (id, url) => $("#" + id)?.addEventListener("click", () => invoke("open_project_link", { url }).catch((e) => toast(String(e))));
  link("sup-repo", base);
  link("sup-bug", base + "/issues/new?labels=bug");
  link("sup-issues", base + "/issues");
  link("sup-releases", base + "/releases");
  link("sup-telegram", "https://t.me/ACCI_DEV");
  $("#copyTelegram").onclick = async () => {
    try { await navigator.clipboard.writeText("@ACCI_DEV"); toast("شناسه کپی شد."); }
    catch { toast("کپی انجام نشد. شناسه: @ACCI_DEV"); }
  };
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
    <div class="update-hero"><div class="update-glyph">${eliteIcon("update")}</div><div>
      <span class="plus-kicker">RELEASE CHANNEL / STABLE</span><h3>به‌روزرسانی LingoPlay AI</h3>
      <p>نسخه‌های رسمی را از GitHub بررسی و نصب کنید.</p></div></div>
    <div class="form" id="update-form">
      <div class="release-grid"><div><small>نسخهٔ برنامه</small><strong dir="ltr" id="update-current">—</strong></div>
      <div><small>نسخهٔ در دسترس</small><strong dir="auto" id="update-available">—</strong></div></div>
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
    } catch (e) {
      const dns = /dns|11001|no such host|failed to lookup address/i.test(String(e));
      say(dns ? (cfg.ui_lang === "en"
        ? "Could not resolve GitHub's address. Check your connection and DNS, then try again."
        : "نشانی گیت‌هاب پیدا نشد. اتصال اینترنت و تنظیمات DNS را بررسی کنید و دوباره تلاش کنید.")
        : `${t("خطا در بررسی:")} ${e}`, true);
    }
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
      if (g) { g.cover = data; g.localCover = data; persistCover(g.id, data); saveGames(); renderHero(); renderCards(); toast(t("کاور Grand Theft Auto VI نصب شد.")); }
      else toast(t("بازی Grand Theft Auto VI در کتابخانه یافت نشد."));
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
      int maxX = textureSize(tex, 0).x - 1;
      p.x = clamp(p.x, 0, 2 * maxX + 1);
      int tx = p.x >> 1;
      int ty = clamp(height - 1 - p.y, 0, height - 1);
      vec4 s = texelFetch(tex, ivec2(tx, ty), 0) * 255.0;
      float y = ((p.x & 1) == 0 ? s.r : s.b);
      y = (y - yOff) * yScale;
      // Reconstruct centered 4:2:2 chroma without blurring the luma plane.
      int nx = clamp(tx + (((p.x & 1) == 0) ? -1 : 1), 0, maxX);
      vec2 uv = mix(s.ga, texelFetch(tex, ivec2(nx, ty), 0).ga * 255.0, 0.25);
      float u = (uv.x - 128.0) * cScale, v = (uv.y - 128.0) * cScale;
      return clamp(vec3(y + kr * v, y - kgu * u - kgv * v, y + kb * u) / 255.0, 0.0, 1.0);
    }
    void main() {
      ivec2 p = ivec2(gl_FragCoord.xy); vec3 rgb = rgbAt(p);
      if (sharp > 0.0) {
        vec3 blur = (rgbAt(p + ivec2(1,0)) + rgbAt(p - ivec2(1,0)) + rgbAt(p + ivec2(0,1)) + rgbAt(p - ivec2(0,1))) * 0.25;
        rgb += vec3(clamp(dot(rgb - blur, vec3(0.2126,0.7152,0.0722)) * sharp, -0.07, 0.07));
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
function showCaptureStatus(el, text) {
  // Long driver errors must not determine the window width or dominate the dashboard.
  el.title = text;
  const missing = /not found\s*\(unplugged\?\)/i.test(text);
  el.textContent = (el.id === "captureStatus" || el.id === "missionStatus") && missing
    ? "دستگاه کپچر متصل نیست" : text;
}
// The library's link monitor: the same capture state the studio and top bar use, shown as the
// command-center radar (online / standby) without inventing a second source of truth.
function syncCommandCenter(live, statusText, size) {
  const conn = $("#cmdConnection");
  if (!conn) return;
  const state = live ? "online" : "offline";
  conn.dataset.state = state;
  const radar = $("#cmdRadar");
  if (radar) radar.dataset.state = state;
  const signal = $("#cmdSignal");
  if (signal) signal.textContent = live ? "LINK OK" : "NO LINK";
  const label = $("#cmdRadarLabel");
  if (label) label.textContent = live ? "LIVE SIGNAL" : "STANDBY MODE";
  const session = $("#cmdSessionLabel");
  if (session) session.textContent = live ? "لینک تصویر برقرار است" : (statusText || "در انتظار اتصال");
  const code = $("#cmdSessionCode");
  if (code) code.textContent = live ? "LIVE LINK" : "SYSTEM STANDBY";
  $("#cmdSessionDot")?.classList.toggle("off", !live);
  const res = $("#cmdRes");
  if (res) res.textContent = live && size && size.w && size.h ? `${size.w}×${size.h}` : "—";
}
function onPreviewFrame(payload) {
  const p = payload || {};
  frameStatus = I18N?.tMsg ? I18N.tMsg(p.status || "") : (p.status || "");
  frameSize = { w: num(p.w, 0), h: num(p.h, 0) };
  const statusText = frameStatus || t("منبع متصل نیست");
  for (const id of ["captureStatus", "missionStatus", "source-status", "overlay-status"]) {
    const el = $(`#${id}`);
    if (el && id !== "source-status") {
      showCaptureStatus(el, statusText);
    }
  }
  $("#captureDot")?.classList.toggle("off", !p.live);
  $("#captureDot")?.classList.toggle("on", !!p.live);
  $("#railStatusDot")?.classList.toggle("off", !p.live);
  $("#railStatusDot")?.classList.toggle("on", !!p.live);
  syncCommandCenter(!!p.live, statusText, frameSize);
  $("#liveDot")?.classList.toggle("off", !p.live);
  $("#liveDot")?.classList.toggle("on", !!p.live);
  $("#empty").style.display = p.live ? "none" : "";
  $("#viewport").classList.toggle("v2-connected", !!p.live);
  $("#v2Signal span").textContent = p.live ? t("تصویر متصل") : t("بدون سیگنال");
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
    for (const key of Object.keys(lastSegs)) forgetBlock(key);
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
  const resized = shown.w !== frameSize.w * scale || shown.h !== frameSize.h * scale;
  shown = { w: frameSize.w * scale, h: frameSize.h * scale };
  for (const el of [img, canvas]) {
    el.style.width = `${shown.w}px`; el.style.height = `${shown.h}px`;
    el.style.left = `${(rect.width - shown.w) / 2}px`; el.style.top = `${(rect.height - shown.h) / 2}px`;
  }
  if (resized) drawLayer();
}
new ResizeObserver(fitFrame).observe($("#viewport") || document.body);

function forgetBlock(key) {
  for (const store of [lastSegs, lastTextBox, lastLineH, lastGameBox, lastEn, lastSeen,lastPanel]) delete store[key];
}
let layerFrame = 0;
function onTranslation(p) {
  const ev = p || {};
  if (ev.error) { addLog({ error: ev.error, area: ev.area }); return; }
  const isNew = ev.en !== lastEn[ev.area];
  if (!ev.segments?.length) {
    forgetBlock(ev.area);
  } else if (ev.area) {
    lastSegs[ev.area] = ev.segments || [];
    lastEn[ev.area] = ev.en || "";
    // Keep small OCR fluctuations from resizing a stationary label.
    const measured = num(ev.line_h, 0);
    const previous = lastLineH[ev.area];
    if (isNew || !previous || !ev.area.startsWith("pack-") || Math.abs(measured-previous) > previous*.10)
      lastLineH[ev.area] = measured;
    lastTextBox[ev.area] = ev.text_box;
    lastPanel[ev.area] = /^#[0-9a-f]{6}$/i.test(ev.panel_bg) ? ev.panel_bg : null;
    if (ev.game_box) lastGameBox[ev.area] = ev.game_box;
    lastSeen[ev.area] = Date.now();
  }
  if (ev.segments?.length && isNew) addLog(ev);
  if (!layerFrame) layerFrame = requestAnimationFrame(() => { layerFrame = 0; drawLayer(); });
}
function onCaptureStatus(p) {
  const s = typeof p === "string" ? p : (p?.status || "");
  for (const id of ["captureStatus", "missionStatus", "source-status"]) { const el = $(`#${id}`); if (el && s) showCaptureStatus(el, I18N?.tMsg ? I18N.tMsg(s) : s); }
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
    const where = data.area?.startsWith("pack-") ? "Grand Theft Auto VI" : area?.name || data.area || "بازی";
    item.innerHTML = `<div class="source">${esc(time)} · ${esc(where)}</div><p class="en" dir="ltr">${en}</p><p class="fa">${fa}</p>`;
    logBox.querySelectorAll(".logitem.current").forEach((old) => old.classList.remove("current"));
    item.classList.add("current");
  }
  logBox.prepend(item);
  while (logBox.children.length > 120) logBox.lastElementChild.remove();
}
function sampleSegments() {
  const segs = Object.values(lastSegs).find((x) => x?.length);
  return segs || [];
}
function isRoutePrompt(key, x, y) {
  if (!key.startsWith("pack-") || x >= 0.34 || y < 0.5) return false;
  const prompt = (lastEn[key] || "").toLowerCase().replace(/[^a-z]+/g, " ").trim();
  return /^(?:(?:turn|keep|bear|u turn|slight|sharp|merge|exit) (?:left|right)|go straight|continue straight|destination reached|make a u turn)$/.test(prompt);
}
function packMenuLayout(entries) {
  const layout = new Map(), rows = [];
  for (const [key] of entries) {
    if (!key.startsWith("pack-") || !lastTextBox[key]) continue;
    const [x,y,width,height] = lastTextBox[key];
    const label = (lastEn[key] || "").toLowerCase().replace(/[^a-z0-9]+/g," ").trim();
    if (lastPanel[key]) continue;
    if (y >= .75 && /^(scroll|exit|photo studio|select|back|set destination|close menu|add marker|[23]d view|cancel|confirm|accept|apply|reset|continue|skip|return)$/.test(label)) {
      layout.set(key, {kind:"controller", right:x+width});
    } else if (x >= .5 && x+width >= .68 && height < .075) {
      rows.push({key, right:x+width, y, action:/^(chapter \w+|retry (from )?checkpoint|restart mission|quit mission|exit mission)$/.test(label)});
    }
  }
  for (const row of rows) {
    const column = rows.filter(r=>Math.abs(r.right-row.right)<.025 && Math.abs(r.y-row.y)<.32);
    if (!row.action && column.length < 2) continue;
    const edges = column.map(r=>r.right).sort((a,b)=>a-b);
    // Descenders vary between labels of the same menu. Use their median
    // without forcing a larger heading into the body text size.
    const height = lastLineH[row.key];
    const peers = column.map(r=>lastLineH[r.key]).filter(v=>v>0 && Math.max(v,height)<=1.35*Math.min(v,height)).sort((a,b)=>a-b);
    layout.set(row.key, {kind:"menu-row", right:edges[edges.length-1], line:peers[Math.floor(peers.length/2)]});
  }
  return layout;
}
function drawLayer() {
  const el = $("#overlayText");
  if (!el) return;
  const entries = Object.entries(lastSegs).filter(([,segs]) => segs?.length);
  if (!entries.length || !cfg?.overlays_enabled || document.body?.dataset?.view !== "play" || !shown.w) {
    el.style.display = "none";
    el.replaceChildren();
    return;
  }
  const {w,h} = shown;
  const style = cfg.style || {};
  Object.assign(el.style, {display:"block", width:`${w}px`, height:`${h}px`, left:"50%", top:"50%",
    transform:"translate(-50%,-50%)", fontFamily:`'${style.font_family || "Vazirmatn"}', Tahoma, sans-serif`});
  const menu = packMenuLayout(entries);
  const paperLines = entries.filter(([k])=>lastPanel[k] && lastLineH[k]>0).map(([k])=>k);
  const nodes = entries.map(([key,segs], index) => {
    const [x,y,bw,bh] = lastTextBox[key] || [0.5, 0.88 - index * 0.06, 0, 0];
    // Keep the original distance and unit together when OCR returns only
    // the unit. A translated suffix can otherwise cover the route number.
    if (key.startsWith("pack-") && x < .34 && y > .5 &&
        /^(?:[\d.,]+\s*)?(?:mi|km|m|ft|yd|yds)\.?$/i.test((lastEn[key] || "").trim())) return null;
    const block = document.createElement("div");
    block.className = "translated-block";
    block.dir = ["fa","ar","ur"].includes(cfg.target_lang) ? "rtl" : "ltr";
    const pack = key.startsWith("pack-");
    if (pack) block.classList.add("pack-text");
    const route = isRoutePrompt(key, x, y);
    if (route) block.classList.add("route-prompt");
    // Keep multi-line tutorials inside the upper-left HUD panel.
    const paper = pack && lastPanel[key];
    const help = pack && !paper && x < .33 && y < .39 && x+bw/2 < .42 && bw < .48 &&
      (bh > (lastLineH[key] || bh)*1.5 || segs.reduce((n,[s])=>n+s.length,0)>38);
    const item = help ? null : menu.get(key);
    if (item) block.classList.add(item.kind);
    const controller = item?.kind === "controller";
    const caption = pack && !paper && !item && !route && y > .65 && Math.abs(x+bw/2-.5) < .12;
    let line = item?.line || lastLineH[key];
    if (paper) {
      const peers = paperLines.filter(k=>Math.abs(lastTextBox[k][0]-x)<.05)
        .map(k=>lastLineH[k]).filter(v=>Math.max(v,line)<1.4*Math.min(v,line)).sort((a,b)=>a-b);
      if (peers.length>=3) line=peers[Math.floor(peers.length/2)];
    }
    // OCR reports ink height as a fraction of the frame, not the font's
    // em size. Scale one line to the displayed frame, never the paragraph.
    const base = num(style.font_size,26);
    const source = line > 0 ? line*h : 26;
    // Button glyphs and outlines can make a short objective's OCR box
    // taller than its lettering. Bound normal captions at the reference
    // size, scaled with the viewport, without shrinking large banners.
    const reference = 26*h/864;
    const matched = caption && line > 0 && line < .042 && source >= reference*.86
      ? reference : source;
    const size = pack
      ? Math.max(10,Math.min(96,Math.round(matched*base/26)))
      : Math.max(12,Math.min(64,(line || .024)*h*1.08*base/26));
    Object.assign(block.style, {fontSize:`${size}px`, color:style.text_color || "#fff",
      backgroundColor:`${style.bg_color || "#000000"}${Math.round(255*Math.max(0,Math.min(1,num(style.bg_opacity,0.8)))).toString(16).padStart(2,"0")}`,
      minWidth:pack ? "0" : `${Math.min(w,bw*w+6)}px`, minHeight:pack ? "0" : `${bh*h}px`,
      maxWidth:pack ? `${Math.min(w,Math.max(240,w*0.8))}px` : `${Math.min(w,Math.max(150,bw*w*(bh>lastLineH[key]*1.6 ? 1.12 : 2.2)))}px`});
    if (paper) {
      block.classList.add("paper-label");
      block.style.backgroundColor = paper;
      block.style.color = "#192327";
      block.style.minHeight = `${bh*h+3}px`;
      block.style.minWidth = `${bw*w+5}px`;
      block.style.maxWidth = `${Math.max(bw*w+6,Math.min(w*.23,size*10))}px`;
      if (bh>line*1.6) {
        block.style.width = `${bw*w+6}px`;
        block.style.textAlign = "start";
      }
    } else if (help) {
      block.classList.add("hud-help");
      block.style.width = `${Math.min(w*.38,Math.max(bw*w+14,size*7))}px`;
      block.style.minHeight = `${Math.min(h,bh*h+6)}px`;
    } else if (item) {
      block.style.backgroundColor = "transparent";
      block.style.minWidth = `${Math.ceil((item.right-x)*w)+(controller ? 6 : 12)}px`;
      block.style.maxWidth = `${Math.max(bw*w+6, controller ? w*.13 : w*.34)}px`;
    } else if (pack && !route) {
      block.style.minWidth = `${Math.min(w,bw*w+8)}px`;
      block.style.minHeight = `${Math.min(h,bh*h+4)}px`;
      if (!caption) {
        block.classList.add("hud-label");
        const expansion = bh > line*1.5 ? 1.15 : 1.65;
        const limit = Math.min(w*.36,Math.max(size*7,bw*w*expansion));
        block.style.maxWidth = `${Math.min(w,Math.max(bw*w+8,limit))}px`;
      }
    }
    const text = document.createElement("span");
    text.innerHTML = window.AS.segHtml(segs, style.keep_colors !== false);
    block.append(text);
    return {block, fit:(paper || help) && bh>line*1.6 ? bh*h+6 : 0, cx:(x+bw/2)*w, cy:(y+bh/2)*h, anchor:paper ? x*w-3 : help ? x*w-7 : route ? x*w : null, right:item ? item.right*w+(controller ? 3 : 6) : null};
  }).filter(Boolean);
  el.replaceChildren(...nodes.map(n=>n.block));
  for (const {block,fit} of nodes) {
    if (!fit || block.offsetHeight<=fit) continue;
    const size=parseFloat(block.style.fontSize);
    const floor=Math.max(10,Math.ceil(size*.78));
    block.style.fontSize=`${Math.max(floor,Math.floor(size*fit/block.offsetHeight))}px`;
  }
  const boxes = nodes.map(({block,cx,cy,anchor,right}) => {
    const width = block.offsetWidth, height = block.offsetHeight;
    const left = right === null ? (anchor ?? (cx-width/2)) : right-width;
    return {block, width, height, left:Math.max(0,Math.min(w-width,left)), top:Math.max(0,Math.min(h-height,cy-height/2))};
  }).sort((a,b)=>a.top-b.top);
  for (const [i,box] of boxes.entries()) {
    for (const prev of boxes.slice(0,i)) {
      if (box.left < prev.left+prev.width && prev.left < box.left+box.width)
        box.top = Math.min(h-box.height, Math.max(box.top,prev.top+prev.height+1));
    }
    box.block.style.left = `${box.left}px`;
    box.block.style.top = `${box.top}px`;
  }
}
function packNotice() {
  return cfg.ui_lang === "en" ? "Grand Theft Auto VI uses only its installed translation pack. Unmatched text stays in English."
    : "برای Grand Theft Auto VI فقط از بستهٔ نصب‌شده استفاده می‌شود. متن‌هایی که در بسته پیدا نشوند، انگلیسی می‌مانند.";
}
function studioEngine() {
  if (activeProfile()?.game === "gta6") return {id:"pack",name:cfg.ui_lang === "en" ? "Game pack only" : "فقط بستهٔ بازی"};
  return ENGINES.find(e => e.id === cfg.engine);
}
// The Studio's quick settings: the handful of choices a player changes mid-session, bound to the
// same config and save path as the Settings tabs (no parallel state, no second source of truth).
let packScan = null;
const roiScenes = {
  combined:["انتخاب آزاد از همهٔ بخش‌ها","Choose across sections"],
  game:["گیم‌پلی","Gameplay"], phone:["صفحهٔ اصلی موبایل","Phone"],
  contacts:["پیام‌ها و مخاطبان","Messages and contacts"], call:["تماس و پیامک","Calls and texts"],
  settings:["تنظیمات بازی","Game settings"], pause:["منوی توقف","In-game pause menu"],
  map:["نقشه و مأموریت","Map and missions"], map_card:["کارت مکان","Map location"],
  brief:["تاریخچهٔ گفت‌وگوها","Brief"], shop:["فروشگاه و لباس","Shop and clothing"],
  live:["پخش زنده","Livestream"], profile:["شخصیت و پیشرفت","Character and progress"],
  photo:["دوربین و عکاسی","Photo studio"], other:["سایر فعالیت‌ها","Other activities"]
};
function inScene(area,id) {
  return area.id.startsWith(id==="combined" ? "roi_" : `roi_${id}-`);
}
function sceneName(area) {
  const id=area?.id.match(/^roi_([^-]+)-/)?.[1];
  return roiScenes[id]?.[cfg.ui_lang==="en"?1:0] || "";
}
function roiMode() {
  return Object.keys(roiScenes).find(id=>cfg.shown?.[cfg.profile]?.pages?.[`roi_mode_${id}`] &&
    cfg.areas.some(a=>inScene(a,id))) || "";
}
function setRegionMode(id,changes={}) {
  const mode=roiMode();
  if (mode===id && Object.entries(changes).every(([key,on])=>cfg.shown?.[cfg.profile]?.areas?.[key]===on)) return;
  cfg.shown ||= {};
  const prefs=cfg.shown[cfg.profile] ||= {areas:{},pages:{}};
  prefs.pages ||= {};
  prefs.areas ||= {};
  for (const k of Object.keys(roiScenes)) delete prefs.pages[`roi_mode_${k}`];
  if(id) prefs.pages[`roi_mode_${id}`]=true;
  // Keep the combined selection separate from individual scene presets.
  for(const a of cfg.areas.filter(a=>a.id.startsWith("roi_"))) {
    const single=`single:${a.id}`, combined=`combined:${a.id}`;
    if(mode==="combined" && id!=="combined") {
      prefs.areas[a.id]=a.enabled=prefs.areas[single];
    }
    if(!inScene(a,id)) continue;
    const initial=!["roi_game-map_ignore","roi_game-status","roi_other-full"].includes(a.id);
    if(id==="combined" && mode!=="combined") prefs.areas[single]=prefs.areas[a.id] ?? initial;
    const on=changes[a.id] ?? (id==="combined"
      ? prefs.areas[combined] ?? (a.id==="roi_game-subtitle")
      : prefs.areas[a.id] ?? initial);
    if(id==="combined") prefs.areas[combined]=on;
    prefs.areas[a.id]=a.enabled=on;
  }
  for(const key of Object.keys(lastSegs)) if(key.startsWith("pack-")) forgetBlock(key);
  packScan=null;
  save();
  renderRegions();
  showPackScan();
}
function renderRegions() {
  const host=$("#packRegions");
  if (!host) return;
  const areas=cfg.areas.filter(a=>a.id.startsWith("roi_"));
  host.hidden=studioEngine()?.id!=="pack" || !areas.length;
  if (host.hidden) return;
  const en=cfg.ui_lang==="en", mode=roiMode(), select=$("#roiScene");
  const labels=en?1:0;
  $("#roiTitle").textContent=en?"Translation regions":"ناحیه‌های ترجمه";
  select.replaceChildren(new Option(en?"Full screen":"کل تصویر",""));
  for(const [id,names] of Object.entries(roiScenes)) {
    if(areas.some(a=>inScene(a,id))) select.add(new Option(names[labels],id));
  }
  select.value=mode;
  const rows=id=>areas.filter(a=>inScene(a,id));
  const update=setRegionMode;
  select.onchange=()=>update(select.value);
  $("#roiOptions").hidden=!mode;
  if(!mode) return;
  const list=$("#roiList"), map=$("#roiMap"), current=rows(mode);
  const enabled=a=>cfg.shown[cfg.profile].areas?.[a.id] ?? a.enabled;
  const n=current.filter(enabled).length;
  $("#roiCount").textContent=en?`${n} of ${current.length} active`:`${toFaDigits(n)} از ${toFaDigits(current.length)} فعال`;
  for(const [id,on,title] of [["roiAll",true,en?"All":"همه"],["roiNone",false,en?"None":"هیچ‌کدام"]]){
    const btn=$(`#${id}`);
    btn.textContent=title;
    btn.onclick=()=>update(mode,Object.fromEntries(current.map(a=>[a.id,on])));
  }
  list.replaceChildren();map.replaceChildren();
  map.classList.toggle("combined",mode==="combined");
  for(const [i,a] of current.entries()){
    if(mode==="combined" && sceneName(a)!==sceneName(current[i-1])) {
      const heading=document.createElement("h4");
      heading.className="roi-group";
      heading.textContent=sceneName(a);
      list.append(heading);
    }
    const label=document.createElement("label"), box=document.createElement("input"), region=document.createElement("span");
    const number=en?String(i+1):toFaDigits(i+1);
    box.type="checkbox"; box.checked=enabled(a); box.value=a.id;
    box.onchange=()=>{update(mode,{[a.id]:box.checked});$("#roiList").querySelectorAll("input")[i]?.focus({preventScroll:true});};
    label.append(box,`${number} · ${a.name.split("|")[labels] || a.name}`);
    region.textContent=number;
    region.classList.toggle("on",box.checked);
    Object.assign(region.style,{left:`${a.x*100}%`,top:`${a.y*100}%`,width:`${a.w*100}%`,height:`${a.h*100}%`});
    label.onmouseenter=label.onfocusin=()=>region.classList.add("focus");
    label.onmouseleave=label.onfocusout=()=>region.classList.remove("focus");
    list.append(label);map.append(region);
  }
}
function showPackScan() {
  const note = $("#quickEngineNote");
  if (!note || studioEngine()?.id !== "pack") return;
  const en = cfg.ui_lang === "en";
  const scene=roiScenes[roiMode()]?.[en?1:0] || (en?"Full screen":"کل تصویر");
  note.textContent = scene + (en ? " · Pack only" : " · فقط بستهٔ بازی") + (packScan
    ? en ? ` · ${packScan.lines} OCR lines · ${packScan.matches} translations`
      : ` · ${packScan.lines} خط شناسایی‌شده · ${packScan.matches} ترجمه`
    : "");
}
function renderStudioQuick() {
  if (!cfg) return;
  renderRegions();
  const font = $("#quickFont"), size = $("#quickSize"), opacity = $("#quickOpacity");
  const note = $("#quickEngineNote");
  const eng = studioEngine();
  if (note) note.textContent = eng ? `${eng.name} · ${LANGS.find((l) => l[0] === cfg.target_lang)?.[1] || cfg.target_lang}` : "";
  showPackScan();
  if (font) {
    font.innerHTML = fontOptions();
    font.value = cfg.style?.font_family || PERSIAN_FONTS[0].family;
    if (![...font.options].some((o) => o.value === font.value)) font.value = PERSIAN_FONTS[0].family;
    font.onchange = (e) => { cfg.style.font_family = e.target.value; save(); };
  }
  if (size) {
    size.value = num(cfg.style?.font_size, 26);
    if ($("#quickSizeVal")) $("#quickSizeVal").textContent = toFaDigits(size.value);
    size.oninput = (e) => { cfg.style.font_size = Number(e.target.value); if ($("#quickSizeVal")) $("#quickSizeVal").textContent = toFaDigits(e.target.value); save(); };
    size.onchange = () => save();
  }
  if (opacity) {
    opacity.value = Math.round(num(cfg.style?.bg_opacity, 0.65) * 100);
    if ($("#quickOpacityVal")) $("#quickOpacityVal").textContent = toFaDigits(opacity.value) + "٪";
    opacity.oninput = (e) => { cfg.style.bg_opacity = Number(e.target.value) / 100; if ($("#quickOpacityVal")) $("#quickOpacityVal").textContent = toFaDigits(e.target.value) + "٪"; save(false); };
    opacity.onchange = () => save();
  }
  // Ranges follow the same rule as the rest: write the real field, then let save() (150 ms
  // debounce) persist once the player stops moving.
  const bindRange = (id, value, labelId, apply) => {
    const el = $(id);
    if (!el) return;
    el.value = value;
    const paint = () => { if (labelId && $(labelId)) $(labelId).textContent = id === "#quickCaptureFps" ? el.value : toFaDigits(el.value); };
    paint();
    el.oninput = () => { apply(Number(el.value)); paint(); save(false); };
    el.onchange = () => save();
  };
  const bindColor = (id, value, apply) => {
    const el = $(id);
    if (!el) return;
    if (/^#[0-9a-f]{6}$/i.test(String(value || ""))) el.value = value;
    el.oninput = () => { apply(el.value); save(false); };
    el.onchange = () => save();
  };
  const subArea = (cfg.areas || []).find((a) => a.id === "subtitles") || (cfg.areas || [])[0];
  bindColor("#quickTextColor", cfg.style?.text_color, (v) => { cfg.style.text_color = v; });
  bindColor("#quickBgColor", cfg.style?.bg_color, (v) => { cfg.style.bg_color = v; });
  bindRange("#quickPos", Math.round(num(subArea?.out_y, 0.6) * 100), "#quickPosVal", (v) => { if (subArea) subArea.out_y = v / 100; });
  bindRange("#quickBrightness", num(cfg.image_brightness, 0), "#quickBrightnessVal", (v) => { cfg.image_brightness = v; });
  bindRange("#quickContrast", num(cfg.image_contrast, 0), "#quickContrastVal", (v) => { cfg.image_contrast = v; });
  bindRange("#quickSaturation", num(cfg.image_saturation, 100), "#quickSaturationVal", (v) => { cfg.image_saturation = v; });
  bindRange("#quickSharpness", num(cfg.image_sharpness, 0), "#quickSharpnessVal", (v) => { cfg.image_sharpness = v; });
  bindRange("#quickCaptureFps", num(cfg.capture_fps, 12), "#quickCaptureVal", (v) => { cfg.capture_fps = v; });
  const previewWidth = $("#quickPreviewWidth");
  if (previewWidth) {
    previewWidth.innerHTML = [[0, "خودکار"], [960, "۹۶۰"], [1280, "۱۲۸۰"], [1600, "۱۶۰۰"], [1920, "۱۹۲۰"]]
      .map(([v, name]) => `<option value="${v}">${name}</option>`).join("");
    previewWidth.value = String(num(cfg.preview_width, 0));
    previewWidth.onchange = () => { cfg.preview_width = Number(previewWidth.value) || 0; save(); };
  }
  const profileSelect = $("#quickProfile");
  if (profileSelect) {
    profileSelect.innerHTML = gameProfiles(selectedGameId || activeProfile()?.game).map((p) => `<option value="${esc(p.id)}">${esc(profileLabel(p))}</option>`).join("");
    profileSelect.value = cfg.profile || "";
    profileSelect.onchange = () => { chooseProfile(profileSelect.value); renderStudioQuick(); };
  }
  const engineSelect = $("#quickEngine");
  if (engineSelect) {
    engineSelect.disabled = eng?.id === "pack";
    engineSelect.innerHTML = (engineSelect.disabled ? [eng] : ENGINES).map((e) => `<option value="${e.id}">${esc(e.name)}</option>`).join("");
    engineSelect.value = eng?.id || "local";
    engineSelect.onchange = () => { cfg.engine = engineSelect.value; renderEngines(); updateGlance(); save(false); renderStudioQuick(); };
  }
  const overlay = $("#quickOverlay"), live = $("#quickLive");
  if (overlay) {
    overlay.classList.toggle("on", !!cfg.overlays_enabled);
    overlay.onclick = () => { cfg.overlays_enabled = !cfg.overlays_enabled; save(); renderStudioQuick(); };
  }
  if (live) {
    live.classList.toggle("on", !!cfg.live_translations);
    live.onclick = () => { cfg.live_translations = !cfg.live_translations; save(); renderStudioQuick(); };
  }
}

function updateGlance() {
  if (!cfg) return;
  const eng = studioEngine();
  const lang = LANGS.find((l) => l[0] === cfg.target_lang);
  const source = cfg.window_title || (frameStatus || t("منبع متصل نیست"));
  const set = (id, v) => { const el = $(`#${id}`); if (el && v != null) el.textContent = v; };
  set("sourceLabel", source.length > 26 ? `${source.slice(0, 24)}…` : source);
  set("engineLabel", eng?.name || cfg.engine);
  set("langLabel", lang?.[1] || cfg.target_lang);
  set("fpsLabel", `${cfg.capture_fps || 12} FPS`);
  set("missionEngine", eng?.name || cfg.engine);
  set("missionLang", lang?.[1] || cfg.target_lang);
  set("cmdFps", String(cfg.capture_fps || 12));
  set("railStatusText", frameStatus || t("محیط آماده"));
  syncToggleButtons();
  const st = $("#captureStatus");
  if (st && !frameStatus) st.textContent = t("تصویر متصل نیست");
  updateEngineChip();
}

// The top bar's second live chip: the offline engine's actual availability comes from the
// existing `has_offline` IPC. It is not a claim about a provider's connection.
let offlineReady = null;
let offlineProbe = null;
async function updateEngineChip() {
  if (offlineProbe === null) offlineProbe = invoke("has_offline").then((v) => v === true).catch(() => false);
  offlineReady = await offlineProbe;
  const dot = $("#engineDot"), text = $("#engineStatus");
  if (dot) {
    dot.classList.toggle("on", offlineReady);
    dot.classList.toggle("off", !offlineReady);
  }
  if (text) text.textContent = offlineReady ? t("موتور آفلاین آماده") : t("موتور آفلاین در دسترس نیست");
}

// ---------------------------------------------------------------- fullscreen / commands ----------------------------------------------------------------

function isFullscreen() { return document.documentElement.classList.contains("fullscreen"); }
async function setFullscreen(on) {
  if (on && document.body.dataset.view !== "play") setView("play");
  document.documentElement.classList.toggle("fullscreen", on);
  const bar = document.querySelector(".screencontrols");
  bar?.classList.remove("show");
  if (on) {
    if (bar?.contains(document.activeElement)) document.activeElement.blur();
    fsWakeCursor();
  }
  else {
    clearTimeout(fsCursorTimer);
    document.documentElement.classList.remove("cursor-idle");
  }
  $("#full")?.setAttribute("title", on ? t("خروج از تمامصفحه") : t("تمامصفحه"));
  try { await window.__TAURI__.window.getCurrentWindow().setFullscreen(on); }
  catch (e) { log({ error: String(e) }); }
  requestAnimationFrame(fitFrame);
}
// One idle deadline for the pointer and the dock. A mouse click can leave a
// button focused indefinitely; keyboard navigation must still keep controls visible.
let fsCursorTimer = 0;
function fsWakeCursor() {
  document.documentElement.classList.remove("cursor-idle");
  clearTimeout(fsCursorTimer);
  fsCursorTimer = setTimeout(() => {
    if (!isFullscreen() || document.querySelector("dialog[open]")) return;
    const bar = document.querySelector(".screencontrols");
    if (bar?.querySelector(":focus-visible")) return;
    if (bar?.contains(document.activeElement)) document.activeElement.blur();
    bar?.classList.remove("show");
    document.documentElement.classList.add("cursor-idle");
  }, 2500);
}
function fsShowControls() {
  if (!isFullscreen()) return;
  document.querySelector(".screencontrols")?.classList.add("show");
  fsWakeCursor();
}
document.addEventListener("pointermove", fsShowControls);
document.addEventListener("pointerdown", fsShowControls, true);
document.addEventListener("keydown", e => {
  if (e.key === "Tab") fsShowControls();
}, true);
document.addEventListener("focusout", () => { if (isFullscreen()) fsWakeCursor(); });
document.addEventListener("close", () => {
  if (isFullscreen()) fsWakeCursor();
}, true);
const COMMANDS = [
  { id: "library", label: "رفتن به کتابخانه", keys: "Alt 1", action: () => setView("library") },
  { id: "play", label: "رفتن به استودیو", keys: "Alt 2", action: () => setView("play") },
  { id: "translation-hub", label: "بسته‌های ترجمه", keys: "Alt 3", action: () => setView("translation-hub") },
  { id: "settings", label: "رفتن به تنظیمات", keys: "Alt 9", action: () => setView("settings") },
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

let demoTimer = null, demoIndex = 0;
function stopStudioDemo() {
  if (demoTimer === null) return;
  clearInterval(demoTimer);
  demoTimer = null;
  $("#studioLaunch span").textContent = t("اجرای نمونه");
}
function addDemoLog() {
  const demo = [
    ["Open the map and set a destination.", "نقشه رو باز کن و مقصد رو مشخص کن."],
    ["Lucia: We're not done yet.", "لوسیا: هنوز کارمون تموم نشده."],
    ["Wait for me by the car.", "کنار ماشین منتظرم بمون."],
    ["Turn left at the next light.", "سر چراغ بعدی بپیچ چپ."],
    ["New message from Cal", "پیام جدید از کال"],
    ["I'll send you the address.", "آدرس رو برات می‌فرستم."],
    ["We made it!", "رسیدیم!"],
    ["Checkpoint reached", "به نقطهٔ ذخیره رسیدی."]
  ];
  const [en, fa] = demo[demoIndex++ % demo.length];
  addLog({ area: t("نمونه"), en, segments: [[fa, "#e3d6bc"]] });
}
function copyLog() {
  const text = $$("#log .logitem").map((i) => i.textContent).join("\n");
  navigator.clipboard?.writeText(text)?.then(() => toast(t("کپی شد")))?.catch(() => toast(t("خطا در کپی")));
}

function renderAll() {
  if (!cfg) return;
  if ($("#setting-source")) renderSource($("#setting-source"));
  if ($("#setting-system")) renderSystem($("#setting-system"));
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
    rememberSecrets(cfg);
    if (window.AS?.setLang) window.AS.setLang(cfg.target_lang || "fa");
    I18N?.setLang?.(cfg.ui_lang || "fa");
    try { previewOn = localStorage.getItem("lingo.preview") !== "off"; } catch { previewOn = true; }
    $("preview-on") && ($("preview-on").checked = previewOn);
    $("#previewBtn")?.classList.toggle("on", previewOn);
    hydrate();
    renderLibrary();
    loadGameAssets();
    loadRoadmap();
    renderSettingsNav();
    setupEvents();
    updateGlance();
    renderStudioQuick();
    listenEvents();
    syncCatalog();
    // System Persian fonts arrive from the OS list: refresh the pickers once they are known.
    loadSystemFonts().then(() => {
      const sel = $("#qb-font");
      if (sel) { const value = sel.value; sel.innerHTML = fontOptions(); sel.value = value; }
      renderStudioQuick();
    });
  } catch (e) {
    log({ error: String(e) });
    cfg = migrate(null);
    hydrate(); renderLibrary(); renderSettingsNav(); setupEvents();
    syncCatalog();
    loadRoadmap();
  }
}

function setupEvents() {
  setInterval(refreshIfDue, 60000);
  document.addEventListener("visibilitychange", refreshIfDue);
  window.addEventListener("focus", refreshIfDue);
  selectRail("library");
  $("#roadmap").addEventListener("click", e => {
    if (e.target.closest(".release-open")) {
      $("#hubSearch").value = e.target.closest("article").dataset.id;
      $('[data-hub-filter="all"]')?.click();
      setView("translation-hub");
      return;
    }
    const button = e.target.closest(".roadmap-watch");
    if (!button) return;
    const id = button.closest("article").dataset.id;
    toggleTracked(id);
    button.setAttribute("aria-pressed", String(trackedTitles.has(id)));
    if ($("#roadmapTracked").getAttribute("aria-pressed") === "true") renderRoadmap();
    else updateRadar();
  });
  $("#roadmapTracked").addEventListener("click", ({currentTarget: b}) => {
    b.setAttribute("aria-pressed", String(b.getAttribute("aria-pressed") !== "true"));
    renderRoadmap();
  });
  $$(".roadmap-head [data-layout]").forEach(b => b.addEventListener("click", () => {
    $("#roadmap").classList.toggle("is-list", b.dataset.layout === "list");
    $$(".roadmap-head [data-layout]").forEach(x => x.setAttribute("aria-pressed", String(x === b)));
  }));
  // View navigation and quick setting jumps (static elements, attached once).
  $$("button[data-view]").forEach((b) => b.addEventListener("click", () => {
    if (b.dataset.profile) useProfile(b.dataset.profile);
    setView(b.dataset.view);
  }));
  $$("[data-setting]").forEach((b) => b.addEventListener("click", () => {
    if (b.dataset.profile) useProfile(b.dataset.profile);
    openSettingTab(b.dataset.setting); setView("settings", currentTab);
  }));
  // Control Deck rail: the roadmap and favourites are actions on the library, not new views.
  $$('[data-lp-action="roadmap"]').forEach((b) => b.addEventListener("click", () => {
    setView("library", "roadmap");
    $("#releaseRadar").scrollIntoView({block:"start"});
  }));
  $$('[data-lp-action="favorites"]').forEach((b) => b.addEventListener("click", () => {
    setView("library", "favorites");
    favFilter = true;
    $("#favFilter")?.classList.add("active");
    $("#favFilter")?.setAttribute("aria-pressed", "true");
    renderCards();
    $("#cards")?.scrollIntoView({ behavior: "smooth", block: "start" });
  }));
  $("#railCommand")?.addEventListener("click", () => $("#commandOpen")?.click());
  $("#railLaunch")?.addEventListener("click", () => setView("play"));
  $("#railHelp")?.addEventListener("click", () => {
    const panel = $("#railShortcuts");
    if (!panel) return;
    panel.hidden = !panel.hidden;
    $("#railHelp").setAttribute("aria-expanded", String(!panel.hidden));
  });
  $("#topLaunch")?.addEventListener("click", () => setView("play"));
  $("#heroLaunch")?.addEventListener("click", () => {
    const g = games.find((x) => x.id === selectedGameId) || games[0];
    const pack = g ? (packRows.find((p) => p.game === g.id && p.lang === "fa") || packRows.find((p) => p.game === g.id)) : null;
    if (pack && !(pack.installed || pack.bundled)) installPack(pack.game, pack.lang);
    else if (pack) launchSelectedGame();
  });
  $("#heroStudio")?.addEventListener("click", launchSelectedGame);
  $("#uploadCover")?.addEventListener("click", () => $("#activeCoverFile")?.click());
  $("#activeCoverFile")?.addEventListener("change", (e) => {
    const file = e.target.files?.[0];
    const g = games.find((x) => x.id === selectedGameId);
    if (!file || !g) return;
    readImage(file, (data) => { g.cover = data; persistCover(g.id, data); saveGames(); renderHero(); renderCards(); toast(t("کاور ذخیره شد.")); });
  });
  $("#sortGames")?.addEventListener("change", (e) => { sortMode = e.target.value; localStorage.setItem("lingo.sort", sortMode); renderCards(); });
  $("#favFilter")?.addEventListener("click", () => {
    favFilter = !favFilter;
    selectRail(favFilter ? "favorites" : "library");
    $("#favFilter").classList.toggle("active", favFilter);
    $("#favFilter").setAttribute("aria-pressed", String(favFilter));
    renderCards();
  });
  $$("[data-rail-filter]").forEach((b) => b.addEventListener("click", () => setLibraryFilter(b.dataset.railFilter)));
  $("#search")?.addEventListener("input", renderCards);
  $("#roadmapSearch")?.addEventListener("input", renderRoadmap);
  $("#roadmapPlatform")?.addEventListener("change", renderRoadmap);
  $("#hubRefresh")?.addEventListener("click", async () => {
    const b = $("#hubRefresh");
    if (b) b.disabled = true;
    await syncCatalog();
    renderTranslationHub();
    if (b) b.disabled = false;
  });
  $("#hubSearch")?.addEventListener("input", renderTranslationHub);
  $("#hubCovers").addEventListener("click", async ({currentTarget: button}) => {
    button.disabled = true;
    try { await Promise.all([loadGameAssets(), loadRoadmap()]); }
    finally { button.disabled = false; }
  });
  $("#hubRows").addEventListener("click", e => {
    const card = e.target.closest(".pv-gamecard");
    if (!card) return;
    const entry = vaultEntries().find(item => item.key === card.dataset.key);
    if (!entry) return;
    const action = e.target.closest("[data-pack-action]");
    if (action) return runVaultAction(action.dataset.packAction, entry.pack);
    if (e.target.closest(".pv-details")) showVaultDetails(entry);
    if (e.target.closest(".pv-watch")) {
      toggleTracked(entry.id);
      renderRoadmap();
      renderTranslationHub();
      const current = $(`#hubRows [data-key="${CSS.escape(entry.key)}"] .pv-watch`);
      (current || $('[data-hub-filter="watch"]')).focus({preventScroll:true});
    }
  });
  $("#hubClose").addEventListener("click", () => $("#hubDialog").close());
  $("#hubInfo").addEventListener("click", e => {
    const action = e.target.closest("[data-pack-action]");
    if (!action) return;
    const dialog = $("#hubDialog");
    const entry = vaultEntries().find(item => item.key === dialog.dataset.key);
    dialog.close();
    runVaultAction(action.dataset.packAction, entry?.pack);
  });
  $$("[data-hub-filter]").forEach((b) => b.addEventListener("click", () => {
    hubFilter = b.dataset.hubFilter || "all";
    $$("[data-hub-filter]").forEach(x => {
      x.classList.toggle("pv-active", x === b);
      x.setAttribute("aria-pressed", String(x === b));
    });
    renderTranslationHub();
  }));
  $("#layoutToggle")?.addEventListener("click", () => {
    $("#cards").classList.toggle("listmode");
    $("#layoutToggle").innerHTML = icon($("#cards").classList.contains("listmode") ? "grid" : "list");
  });
  $("#previewBtn")?.addEventListener("click", () => setPreview(!previewOn));
  $("#focusMode")?.addEventListener("click", () => {
    document.documentElement.classList.toggle("focus-view");
    $("#focusMode")?.classList.toggle("on", document.documentElement.classList.contains("focus-view"));
  });
  $("#overlayBtn")?.addEventListener("click", () => { cfg.overlays_enabled = !cfg.overlays_enabled; syncToggleButtons(); save(); });
  $("#hideBtn")?.addEventListener("click", () => { cfg.cover_english = !cfg.cover_english; syncToggleButtons(); save(false); });
  $("#fpsBtn")?.addEventListener("click", () => { cfg.fps_badge = !cfg.fps_badge; syncToggleButtons(); save(false); });
  $("#snap")?.addEventListener("click", takeSnapshot);
  const drawer = $("#studioQuick");
  $("#imgSettings")?.addEventListener("click", async () => {
    if (isFullscreen()) await setFullscreen(false);
    renderStudioQuick();
    drawer.showModal();
  });
  $("#quickCollapse").addEventListener("click", () => drawer.close());
  drawer.addEventListener("click", e => {
    if (e.target === drawer && e.clientX > drawer.getBoundingClientRect().right) drawer.close();
  });
  $("#full")?.addEventListener("click", () => setFullscreen(!isFullscreen()));
  $("#copyLog")?.addEventListener("click", copyLog);
  const emptyFeed = $("#log .logempty").cloneNode(true);
  $("#clear").addEventListener("click", () => {
    stopStudioDemo();
    demoIndex = 0;
    $("#log").replaceChildren(emptyFeed.cloneNode(true));
  });
  $("#studioLaunch").addEventListener("click", () => {
    if (demoTimer !== null) return stopStudioDemo();
    addDemoLog();
    demoTimer = setInterval(addDemoLog, 4500);
    $("#studioLaunch span").textContent = t("توقف نمونه");
  });
  $("#demo")?.addEventListener("click", addDemoLog);
  $("#commandOpen")?.addEventListener("click", openCommand);
  $("#closeCommand")?.addEventListener("click", closeCommand);
  $("#commandSearch")?.addEventListener("input", filterCommands);
  document.addEventListener("keydown", (e) => {
    if (drawer.open || $("#hubDialog").open || $("#packRemoval").open) return;
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") { e.preventDefault(); openCommand(); }
    else if (e.key === "Escape") { if (isFullscreen()) setFullscreen(false); else closeCommand(); }
    else if (e.key === "F11" && !e.repeat) { e.preventDefault(); setFullscreen(!isFullscreen()); }
    else if (e.altKey && /^[1-9]$/.test(e.key)) { e.preventDefault(); $$(".lp-nav")[Number(e.key) - 1]?.click(); }
    else if (e.altKey && e.key === "0") { e.preventDefault(); setView("diagnostics"); }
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
  on("pack-scan", (scan) => { packScan = scan; showPackScan(); });
  on("status-msg", (s) => { if (s) log({ info: I18N?.tMsg ? I18N.tMsg(s) : s }); });
  on("config", (c) => {
    // The save we just made comes back as an event. While local edits are still being written,
    // the in-memory settings are newer than that echo, so applying it would undo rapid changes
    // (two toggles less than a second apart lost the first one). Keep the local state and let the
    // last save's echo land once the burst is over.
    if (Date.now() - localSaveAt < 700) return;
    rememberSecrets(c); cfg = migrate(c); if (window.AS?.setLang) window.AS.setLang(cfg.target_lang || "fa"); I18N?.setLang?.(cfg.ui_lang || "fa"); updateGlance(); renderStudioQuick(); renderSettingsNav(false);
  });
  on("snapshot", (s) => { lastSnap = s; if ($("#setting-snapshot")) renderSnapshot($("#setting-snapshot")); });
  on("pack-progress", (p) => {
    if (!p || !p.game || !p.lang) return;
    const key = packKey(p.game, p.lang);
    if (p.operation_id && packOperationIds[key] && packOperationIds[key] !== p.operation_id) return;
    if (p.operation_id) packOperationIds[key] = p.operation_id;
    const done = Number(p.done) || 0;
    const total = Number(p.total) || 0;
    packProgress[key] = { done, total };
    // A short average of the last samples: enough to show a useful rate without a timer.
    const now = performance.now();
    const prev = packSpeed[key];
    if (prev && now - prev.at >= 400 && done >= prev.done) {
      const instant = (done - prev.done) / ((now - prev.at) / 1000);
      packSpeed[key] = { at: now, done, bps: prev.bps ? prev.bps * 0.7 + instant * 0.3 : instant };
    } else {
      packSpeed[key] = { at: now, done, bps: prev?.bps || 0 };
    }
    if (p.state === "cancelled") {
      packBusy.delete(key);
      renderTranslationHub();
    }
    const pct = total > 0 ? Math.max(0, Math.min(100, (done / total) * 100)) : 0;
    const speed = packSpeed[key].bps;
    const text = `${fmtBytes(done)} / ${fmtBytes(total)}${speed > 0 ? ` · ${fmtBytes(speed)}/s` : ""}`;
    // The same package can be shown in the library and in the hub: update every copy in place.
    document.querySelectorAll(`[data-pack="${CSS.escape(key)}"]`).forEach((row) => {
      const bar = row.querySelector(".pack-progress-bar, .hub-progress > div");
      const txt = row.querySelector(".pack-bytes");
      if (bar) bar.style.width = `${pct.toFixed(1)}%`;
      if (txt) txt.textContent = text;
    });
  });
  on("quick-hotkey", (v) => {
    const id = v === "overlays" ? "overlays_enabled" : v === "cover" ? "cover_english" : null;
    const el = id && $(`#${id}`);
    if (el) { el.checked = !el.checked; el.dispatchEvent(new Event("change")); }
  });
  on("snap-hotkey", () => takeSnapshot());
}

document.addEventListener("DOMContentLoaded", loadConfig);

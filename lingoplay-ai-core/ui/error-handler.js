// Bounded, sanitized reporting for unexpected frontend failures.
//
// Errors must never print credentials or flood the log. The guard is installed once; repeated
// messages are suppressed for a short window and the stored history is capped.
(function (root, factory) {
  const api = factory();
  if (typeof module === "object" && module.exports) module.exports = api;
  else if (root) {
    root.ErrorGuard = api;
    api.install(root);
  }
})(typeof window !== "undefined" ? window : null, function () {
  const MAX_ERRORS = 50;
  const DEDUPE_MS = 10000;

  function sanitize(input) {
    let s = String(input == null ? "" : input);
    // common credential shapes
    s = s.replace(/sk-[A-Za-z0-9_-]{10,}/g, "[redacted]");
    s = s.replace(/gho_[A-Za-z0-9_-]{10,}/g, "[redacted]");
    s = s.replace(/ghp_[A-Za-z0-9_-]{10,}/g, "[redacted]");
    s = s.replace(/AKIA[0-9A-Z]{12,}/g, "[redacted]");
    s = s.replace(/Bearer\s+[A-Za-z0-9._~+\/=-]{8,}/gi, "Bearer [redacted]");
    s = s.replace(/((?:authorization|x-api-key|x-auth-token)\s*[:=]\s*["']?)([^"'\s,}]+)/gi, "$1[redacted]");
    s = s.replace(/([?&](?:api[_-]?key|token|key|password|secret|signature)=)[^&#\s]+/gi, "$1[redacted]");
    // JSON / query fields whose names say they are secrets
    s = s.replace(/("?(?:api[_-]?key|deepl_key|azure_key|google_key|libre_key|claude_key|openai_key|custom_key|snap_azure_key|snap_gemini_key|obs_password|install_id|token)"?\s*[:=]\s*")[^"]*/gi, "$1[redacted]");
    return s.slice(0, 2000);
  }

  function createGuard(target, options) {
    const opts = options || {};
    const max = opts.max || MAX_ERRORS;
    const dedupe = opts.dedupeMs || DEDUPE_MS;
    const errors = [];
    const seen = new Map();
    let dropped = 0;
    let reporting = false;

    function report(kind, message, stack) {
      if (reporting) return false;
      const now = Date.now();
      // Dedupe state is also bounded; stale keys must not survive a long-running session.
      for (const [key, at] of seen) {
        if (now - at >= dedupe) seen.delete(key);
      }
      const clean = sanitize(message);
      const key = kind + "|" + clean;
      const last = seen.get(key) || 0;
      if (now - last < dedupe) return false;
      seen.set(key, now);
      while (seen.size > max * 4) seen.delete(seen.keys().next().value);
      if (errors.length >= max) {
        errors.shift();
        dropped++;
      }
      errors.push({ kind, message: clean, stack: sanitize(stack || "").slice(0, 2000), at: now });
      // valuable for diagnostics, never a credential
      reporting = true;
      try {
        if (target && typeof target.console === "object") target.console.error("[LingoPlay] " + clean);
        if (target && typeof target.toast === "function") {
          try { target.toast("خطای غیرمنتظره رخ داد؛ جزئیات در گزارش برنامه ثبت شد."); } catch { /* no recursion */ }
        }
      } finally {
        reporting = false;
      }
      return true;
    }

    return { errors, report, sanitize, dropped: () => dropped };
  }

  function install(target) {
    if (!target || target.__lingoplayErrorGuard) return target && target.__lingoplayErrorGuard;
    const guard = createGuard(target);
    target.__lingoplayErrorGuard = guard;
    target.__lpErrors = guard.errors;
    target.addEventListener("error", (e) => {
      const msg = e && (e.message || (e.error && e.error.message)) || "unexpected error";
      const stack = e && (e.error && e.error.stack || (e.filename ? `${e.filename}:${e.lineno}:${e.colno}` : ""));
      guard.report("error", msg, stack);
    });
    target.addEventListener("unhandledrejection", (e) => {
      const reason = e && e.reason;
      const msg = reason && (reason.message || reason) || "unhandled promise rejection";
      guard.report("rejection", msg, reason && reason.stack);
    });
    return guard;
  }

  return { install, createGuard, sanitize, MAX_ERRORS };
});

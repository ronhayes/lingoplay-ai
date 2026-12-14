// Credential-change intent for the settings screen.
//
// A credential is sent as "cleared" only after the player actually emptied that field. A
// settings event that comes without a value (redacted, stale, imported) never marks one; and a
// key the player deleted is not brought back by a stale non-empty event.
(function (root, factory) {
  const api = factory();
  if (typeof module === "object" && module.exports) module.exports = api;
  else root.SecretIntent = api;
})(typeof globalThis !== "undefined" ? globalThis : this, function () {
  const KEYS = [
    "deepl_key", "azure_key", "google_key", "libre_key", "claude_key", "openai_key", "custom_key",
    "snap_azure_key", "snap_gemini_key", "obs_password",
  ];

  function create() {
    let backend = {};
    const pendingClear = new Set();
    const deleted = new Set();

    return {
      remember(c) {
        if (!c) return;
        for (const k of KEYS) {
          if (deleted.has(k)) continue;
          if (typeof c[k] === "string" && c[k]) backend[k] = c[k];
        }
      },
      mark(key, value) {
        if (!KEYS.includes(key)) return;
        if (value === "") {
          pendingClear.add(key);
          deleted.add(key);
        } else {
          pendingClear.delete(key);
          deleted.delete(key);
          backend[key] = value;
        }
      },
      clearedKeys(cfg) {
        return KEYS.filter((k) => cfg[k] === "" && pendingClear.has(k));
      },
      commit(payload, current) {
        if (!payload) return;
        // an acknowledgement for an older snapshot must not erase a newer edit: a key is only
        // committed when the live value still is the value that was sent
        const live = current || {};
        for (const k of KEYS) {
          const sent = typeof payload[k] === "string" ? payload[k] : "";
          const now = typeof live[k] === "string" ? live[k] : "";
          if (sent !== now) continue;
          if (sent) {
            backend[k] = sent;
            deleted.delete(k);
            pendingClear.delete(k);
          } else if ((payload.cleared_keys || []).includes(k)) {
            delete backend[k];
            pendingClear.delete(k);
            deleted.add(k);
          }
        }
      },
      // for tests/debug only
      state() {
        return { backend: { ...backend }, pendingClear: [...pendingClear], deleted: [...deleted] };
      },
    };
  }

  return { KEYS, create };
});

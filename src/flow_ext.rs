// SPDX-License-Identifier: GPL-3.0-only

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::i18n::tr;
use crate::paths::state_root;

pub const FLOW_URL: &str = "https://flow.google.com";

const MANIFEST_JSON: &str = r#"{
  "manifest_version": 3,
  "name": "ag-unblock — Google Flow",
  "version": "1.0.0",
  "description": "Unlocks Google Flow client-side region gate (requires VPN).",
  "content_scripts": [
    {
      "matches": [
        "https://flow.google.com/*",
        "https://labs.google/fx/*"
      ],
      "js": [
        "flow-patch.js"
      ],
      "run_at": "document_start",
      "world": "MAIN"
    }
  ]
}
"#;

const FLOW_PATCH_JS: &str = r#"// SPDX-License-Identifier: GPL-3.0-only
// ag-unblock — Google Flow client-side region gate patch (MAIN world, document_start).
// Zero permissions, zero network calls, zero telemetry.

(() => {
  "use strict";

  const KEY = "__agUnblockFlow";
  if (window[KEY]) return;

  const ENDPOINT_SUFFIX = "/_/AiSandboxAngularFrontend/data/batchexecute";
  const ENVELOPE_TAG = "wrb.fr";
  const BLOCKED_STATUSES = new Set([4, 5, 6, 7, 8]);
  const ALLOWED_STATUS = 1;

  const stats = {
    version: "1.0.0",
    inspected: 0,
    patched: 0,
    lastRpc: null,
  };
  Object.defineProperty(window, KEY, { value: stats, configurable: false });

  const utf8 = new TextEncoder();
  const utf8Len = (s) => utf8.encode(s).length;
  const utf16Len = (s) => s.length;

  function isTargetUrl(rawUrl) {
    try {
      const u = new URL(String(rawUrl), location.href);
      return u.pathname.endsWith(ENDPOINT_SUFFIX);
    } catch {
      return false;
    }
  }

  function ensureLen(arr, idx) {
    while (arr.length <= idx) arr.push(null);
  }

  function patchRpcPayload(rpcId, payload) {
    if (!Array.isArray(payload)) return false;

    if (rpcId === "cPZSdc") {
      // GetFlowAppConfig: field 31 (index 30) = region supported
      if (payload[30] === true) return false;
      ensureLen(payload, 30);
      payload[30] = true;
      return true;
    }

    if (rpcId === "KV2T2d" || rpcId === "cO7JOb") {
      // CheckToolAvailability / CheckAppAvailability: field 1 (index 0) = status code
      const cur = payload[0];
      if (cur != null && !BLOCKED_STATUSES.has(cur)) return false;
      ensureLen(payload, 0);
      payload[0] = ALLOWED_STATUS;
      return true;
    }

    return false;
  }

  function patchLine(line) {
    if (!line.startsWith("[[")) return null;
    let chunk;
    try {
      chunk = JSON.parse(line);
    } catch {
      return null;
    }
    if (!Array.isArray(chunk)) return null;

    let changed = 0;
    for (const item of chunk) {
      if (!Array.isArray(item) || item[0] !== ENVELOPE_TAG) continue;
      const rpcId = item[1];
      if (rpcId !== "cPZSdc" && rpcId !== "KV2T2d" && rpcId !== "cO7JOb") continue;
      if (typeof item[2] !== "string") continue;

      let payload;
      try {
        payload = JSON.parse(item[2]);
      } catch {
        continue;
      }

      stats.inspected++;
      if (patchRpcPayload(rpcId, payload)) {
        item[2] = JSON.stringify(payload);
        stats.patched++;
        stats.lastRpc = rpcId;
        changed++;
      }
    }

    return changed > 0 ? JSON.stringify(chunk) : null;
  }

  function updateChunkLength(lines, lenIdx, oldLine, newLine) {
    if (lenIdx < 0) return;
    const m = /^(\s*)(\d+)(\s*)$/.exec(lines[lenIdx]);
    if (!m) return;
    const declared = Number(m[2]);
    const oldClean = oldLine.replace(/\r$/, "");
    const newClean = newLine.replace(/\r$/, "");
    const near = (n) => Math.abs(declared - n) <= 2;
    const measure =
      !near(utf8Len(oldClean)) && near(utf16Len(oldClean)) ? utf16Len : utf8Len;
    const updated = declared + measure(newClean) - measure(oldClean);
    lines[lenIdx] = m[1] + String(updated) + m[3];
  }

  function rewriteBody(body) {
    if (typeof body !== "string" || !body.includes(ENVELOPE_TAG)) return body;
    const lines = body.split("\n");
    let anyChanged = false;

    for (let i = 0; i < lines.length; i++) {
      const hasCr = lines[i].endsWith("\r");
      const rawLine = hasCr ? lines[i].slice(0, -1) : lines[i];
      const replaced = patchLine(rawLine);
      if (replaced !== null) {
        updateChunkLength(lines, i - 1, rawLine, replaced);
        lines[i] = hasCr ? replaced + "\r" : replaced;
        anyChanged = true;
      }
    }

    return anyChanged ? lines.join("\n") : body;
  }

  // --- Hook XMLHttpRequest ---
  const xhrTargets = new WeakSet();
  const xhrCache = new WeakMap();

  const origOpen = XMLHttpRequest.prototype.open;
  XMLHttpRequest.prototype.open = function (method, url, ...rest) {
    if (isTargetUrl(url)) {
      xhrTargets.add(this);
    } else {
      xhrTargets.delete(this);
    }
    xhrCache.delete(this);
    return origOpen.call(this, method, url, ...rest);
  };

  function getPatchedXhrText(xhr, getter) {
    const raw = getter.call(xhr);
    if (!xhrTargets.has(xhr) || typeof raw !== "string") return raw;
    const cached = xhrCache.get(xhr);
    if (cached && cached.raw === raw) return cached.patched;
    const patched = rewriteBody(raw);
    xhrCache.set(xhr, { raw, patched });
    return patched;
  }

  const textDesc = Object.getOwnPropertyDescriptor(
    XMLHttpRequest.prototype,
    "responseText"
  );
  if (textDesc && textDesc.get) {
    const origTextGet = textDesc.get;
    Object.defineProperty(XMLHttpRequest.prototype, "responseText", {
      configurable: true,
      enumerable: textDesc.enumerable,
      get() {
        return getPatchedXhrText(this, origTextGet);
      },
    });
  }

  const respDesc = Object.getOwnPropertyDescriptor(
    XMLHttpRequest.prototype,
    "response"
  );
  if (respDesc && respDesc.get) {
    const origRespGet = respDesc.get;
    Object.defineProperty(XMLHttpRequest.prototype, "response", {
      configurable: true,
      enumerable: respDesc.enumerable,
      get() {
        if (this.responseType === "" || this.responseType === "text") {
          return getPatchedXhrText(this, origRespGet);
        }
        return origRespGet.call(this);
      },
    });
  }

  // --- Hook fetch ---
  if (typeof window.fetch === "function") {
    const origFetch = window.fetch;
    window.fetch = async function (input, init) {
      const url =
        typeof input === "string"
          ? input
          : input instanceof Request
          ? input.url
          : String(input);
      const res = await origFetch.call(this, input, init);
      if (!isTargetUrl(url)) return res;

      try {
        const raw = await res.clone().text();
        const patched = rewriteBody(raw);
        if (patched === raw) return res;

        const headers = new Headers(res.headers);
        headers.delete("content-length");
        headers.delete("content-encoding");
        return new Response(patched, {
          status: res.status,
          statusText: res.statusText,
          headers,
        });
      } catch {
        return res;
      }
    };
  }
})();
"#;

pub fn flow_ext_dir() -> PathBuf {
    state_root().join("ag-unblock-flow-ext")
}

pub fn extract_flow_extension_to(dir: &Path) -> Result<PathBuf, String> {
    fs::create_dir_all(dir).map_err(|e| format!("mkdir {}: {e}", dir.display()))?;
    fs::write(dir.join("manifest.json"), MANIFEST_JSON)
        .map_err(|e| format!("write manifest.json: {e}"))?;
    fs::write(dir.join("flow-patch.js"), FLOW_PATCH_JS)
        .map_err(|e| format!("write flow-patch.js: {e}"))?;
    Ok(dir.to_path_buf())
}

pub fn extract_flow_extension() -> Result<PathBuf, String> {
    extract_flow_extension_to(&flow_ext_dir())
}

pub fn open_folder(dir: &Path) -> Result<(), String> {
    #[cfg(windows)]
    let res = {
        let sys_root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        let explorer = PathBuf::from(sys_root).join("explorer.exe");
        Command::new(explorer).arg(dir).spawn()
    };
    #[cfg(target_os = "macos")]
    let res = Command::new("/usr/bin/open").arg(dir).spawn();
    #[cfg(all(not(windows), not(target_os = "macos")))]
    let res = Command::new("xdg-open").arg(dir).spawn();

    res.map(|_| ()).map_err(|e| e.to_string())
}

pub fn run_flow_ext_output() -> String {
    match extract_flow_extension() {
        Ok(dir) => format!(
            "{}: {}\n\n{}\n1. {}\n2. {}\n3. {}\n4. {}\n5. {}",
            tr("Расширение Google Flow распаковано в", "Google Flow extension extracted to"),
            dir.display(),
            tr("Как установить (Chrome / Edge / Brave / Opera / Vivaldi):", "How to install (Chrome / Edge / Brave / Opera / Vivaldi):"),
            tr("Включите VPN (рекомендуется US или EU).", "Turn on your VPN (US or EU recommended)."),
            tr("Откройте chrome://extensions в браузере.", "Open chrome://extensions in your browser."),
            tr("Включите «Режим разработчика» (переключатель справа сверху).", "Enable Developer mode (top-right toggle)."),
            tr("Нажмите «Загрузить распакованное расширение» и выберите папку выше.", "Click \"Load unpacked\" and select the folder above."),
            tr("Откройте или обновите https://flow.google.com (Ctrl+Shift+R).", "Open or refresh https://flow.google.com (Ctrl+Shift+R).")
        ),
        Err(e) => format!(
            "{}: {e}",
            tr("Ошибка распаковки расширения Google Flow", "Failed to extract Google Flow extension")
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_writes_manifest_and_script() {
        let dir = std::env::temp_dir().join(format!("ag_unblock_flow_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let out = extract_flow_extension_to(&dir).expect("extract should succeed");
        assert_eq!(out, dir);
        let manifest = fs::read_to_string(dir.join("manifest.json")).unwrap();
        let script = fs::read_to_string(dir.join("flow-patch.js")).unwrap();
        assert!(manifest.contains("\"manifest_version\": 3"));
        assert!(manifest.contains("\"world\": \"MAIN\""));
        assert!(script.contains("cPZSdc"));
        assert!(script.contains("KV2T2d"));
        assert!(script.contains("cO7JOb"));
        let _ = fs::remove_dir_all(&dir);
    }
}

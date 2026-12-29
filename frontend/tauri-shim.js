/* BonusVault Tauri v2 IPC Shim
 * Mirrors google.script.run using Tauri's zero-port invoke('bv_rpc') command
 * so the app works identically on macOS, Windows, and Linux with no firewall prompts.
 */
(function () {
  if (window.__bvOfflineApp || window.__bvScriptable) return;
  if (window.google && window.google.script && window.google.script.run) return;

  function invokeRpc(fnName, args) {
    const tauri = window.__TAURI__;
    if (tauri && tauri.core && typeof tauri.core.invoke === "function") {
      return tauri.core.invoke("bv_rpc", { fnName: String(fnName), args: Array.isArray(args) ? args : [] });
    }
    return Promise.reject(new Error("BonusVault backend bridge unavailable."));
  }

  function createRunner(successCb, failureCb, userObj) {
    return new Proxy({}, {
      get(_, prop) {
        if (prop === "withSuccessHandler") {
          return (cb) => createRunner(cb, failureCb, userObj);
        }
        if (prop === "withFailureHandler") {
          return (cb) => createRunner(successCb, cb, userObj);
        }
        if (prop === "withUserObject") {
          return (obj) => createRunner(successCb, failureCb, obj);
        }
        return (...args) => {
          invokeRpc(String(prop), args)
            .then((result) => {
              if (typeof successCb === "function") successCb(result, userObj);
            })
            .catch((err) => {
              const e = err instanceof Error ? err : new Error(String(err || "Unknown error"));
              if (typeof failureCb === "function") failureCb(e, userObj);
              else console.error("[BonusVault RPC]", String(prop), e);
            });
        };
      }
    });
  }

  window.__bvDesktopTauri = true;
  window.google = window.google || {};
  window.google.script = window.google.script || {};
  window.google.script.run = createRunner(null, null, undefined);
})();

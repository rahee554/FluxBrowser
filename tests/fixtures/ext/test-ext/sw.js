// Proves the MV3 service worker starts: beacon to the test's listener (no-cors, no host permission needed).
fetch("http://127.0.0.1:8799/beacon?sw=1", { mode: "no-cors" }).catch(() => {});

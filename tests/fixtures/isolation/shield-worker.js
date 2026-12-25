let imp = 'ran';
try { importScripts('/ads/worker-ad.js'); } catch (e) { imp = 'blocked'; }
fetch('/track/worker.gif').then(r => r.status, () => 'blocked').then(f => postMessage({ imp, fetch: f, ran: self.__workerAd === 1 }));

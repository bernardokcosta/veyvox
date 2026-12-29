// What has to happen before anything is drawn and before the app reads what is kept here.
// The policy of the page allows no script inside of it.

// Until 1.18 everything was kept as `backspace…`. It gets the names it had after that, from
// which the app takes it over.
(function renameStorage() {
  // Tokens and reports of the servers people could add once. Nothing reads them.
  const RETIRED = /^backspace_(instances(_|$)|true_home_status:)/;
  const OLD = /^backspace(?=[-_:])/;
  try {
    // All of them first: moving one changes the places of the others.
    const keys = [];
    for (let index = 0; index < localStorage.length; index++) {
      keys.push(localStorage.key(index));
    }
    for (const key of keys) {
      if (!OLD.test(key)) {
        continue;
      }
      const name = key.replace(OLD, 'veyvox');
      if (!RETIRED.test(key) && localStorage.getItem(name) === null) {
        localStorage.setItem(name, localStorage.getItem(key));
      }
      localStorage.removeItem(key);
    }
  } catch {
    // Nothing can be kept, or there is no more room: what was not moved stays.
  }
})();

// The colours, so that a light page is never dark for a moment. The app has the last word.
(function showColors() {
  const read = (name) => JSON.parse(localStorage.getItem(name) ?? 'null');
  let theme = null;
  try {
    theme = read('veyvox:settings')?.theme ?? read('veyvox-theme')?.state?.preference;
  } catch {
    // Nothing is kept: the colours of the device.
  }
  if (theme !== 'light' && theme !== 'dark') {
    theme = matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark';
  }
  document.documentElement.dataset.theme = theme;
})();

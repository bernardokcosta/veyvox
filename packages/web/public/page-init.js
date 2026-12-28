// What has to happen before the first paint and before the app reads anything it stored.
// Loaded as a blocking script from index.html (the CSP allows no inline one).

// Until 1.18 everything a browser keeps was stored as `backspace…`. Moves it to the names
// of today, so nobody has to sign in or choose their devices again.
(function renameStorage() {
  // Tokens and reports of the servers people could add once. Nothing reads them.
  var RETIRED = /^backspace_(instances(_|$)|true_home_status:)/;
  var OLD = /^backspace(?=[-_:])/;
  try {
    // All of them first: moving one changes the places of the others.
    var keys = [];
    for (var index = 0; index < localStorage.length; index++) keys.push(localStorage.key(index));
    keys.forEach(function (key) {
      if (!OLD.test(key)) return;
      var name = key.replace(OLD, 'veyvox');
      if (!RETIRED.test(key) && localStorage.getItem(name) === null) {
        localStorage.setItem(name, localStorage.getItem(key));
      }
      localStorage.removeItem(key);
    });
  } catch { /* No storage, or a full one: what was not moved stays. */ }
})();

// Picks the theme before the first paint, so a light system never flashes dark.
// src/platform/theme.ts takes over once the app runs; src/platform/theme.test.ts
// checks that both read the same keys and agree.
(function initTheme() {
  var root = document.documentElement;
  var preference = 'auto';
  var system = null;
  try {
    var stored = JSON.parse(localStorage.getItem('veyvox-theme') || 'null');
    if (stored && stored.state) preference = stored.state.preference;
    // Only the Android app writes this: its WebView does not report the system theme.
    system = localStorage.getItem('veyvox-system-theme');
  } catch { /* No storage: follow the system. */ }
  if (system !== 'light' && system !== 'dark') {
    system = window.matchMedia && window.matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark';
  }
  root.setAttribute('data-theme', preference === 'light' || preference === 'dark' ? preference : system);
})();

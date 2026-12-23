// Picks the theme before the first paint, so a light system never flashes dark.
// Loaded as a blocking script from index.html (the CSP allows no inline one).
// src/platform/theme.ts takes over once the app runs; src/platform/theme.test.ts
// checks that both read the same keys and agree.
(function () {
  var root = document.documentElement;
  var preference = 'auto';
  var system = null;
  try {
    var stored = JSON.parse(localStorage.getItem('backspace-theme') || 'null');
    if (stored && stored.state) preference = stored.state.preference;
    // Only the Android app writes this: its WebView does not report the system theme.
    system = localStorage.getItem('backspace-system-theme');
  } catch { /* No storage: follow the system. */ }
  if (system !== 'light' && system !== 'dark') {
    system = window.matchMedia && window.matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark';
  }
  root.setAttribute('data-theme', preference === 'light' || preference === 'dark' ? preference : system);
})();

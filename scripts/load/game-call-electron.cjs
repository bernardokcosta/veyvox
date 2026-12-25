// The desktop app's window without the rest of the app, for game-call.mjs: the
// same switches and web preferences as packages/desktop/src/main.ts, no preload.
const { app, BrowserWindow } = require('electron');

for (const name of ['disable-renderer-backgrounding', 'disable-background-timer-throttling', 'disable-backgrounding-occluded-windows']) {
  app.commandLine.appendSwitch(name);
}
app.on('window-all-closed', () => app.quit());
void app.whenReady().then(() => {
  const window = new BrowserWindow({
    width: 1600, height: 900, show: false,
    webPreferences: { contextIsolation: true, nodeIntegration: false, sandbox: true, backgroundThrottling: false },
  });
  window.showInactive();
  void window.loadURL('about:blank');
});

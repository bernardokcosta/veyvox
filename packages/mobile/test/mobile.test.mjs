import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const read = file => readFileSync(new URL(`../${file}`, import.meta.url), 'utf8');

test('the Android activity loads the real client and keeps native resources origin-scoped', () => {
  const activity = read('android/src/VeyvoxActivity.java');
  assert.match(activity, /new WebView\(this\)/);
  assert.match(activity, /view\.loadUrl\(origin \+ "\/"\)/);
  assert.match(activity, /ServerAddress\.matches\(origin, request\.getOrigin\(\)\.toString\(\)\)/);
  assert.match(activity, /setMixedContentMode\(WebSettings\.MIXED_CONTENT_NEVER_ALLOW\)/);
  assert.match(activity, /handler\.cancel\(\)/);
  assert.doesNotMatch(activity, /addJavascriptInterface|handler\.proceed|NativeActivity/);
});

test('a device change does not restart the Activity, and an alert does not open a second one', () => {
  const manifest = read('android/AndroidManifest.xml');
  const kept = manifest.match(/android:configChanges="([^"]*)"/)?.[1].split('|') ?? [];
  for (const change of ['orientation', 'screenSize', 'smallestScreenSize', 'screenLayout', 'keyboard',
    'keyboardHidden', 'navigation', 'uiMode', 'density', 'fontScale']) {
    assert.ok(kept.includes(change), `the Activity restarts on ${change}`);
  }
  assert.match(manifest, /android:launchMode="singleTop"/);
});

test('a call keeps a typed foreground service that only the app can start', () => {
  const manifest = read('android/AndroidManifest.xml');
  const service = manifest.match(/<service\s+android:name="\.VoiceCallService"[^>]*>/)?.[0] ?? '';
  assert.match(service, /android:exported="false"/);
  assert.match(service, /android:foregroundServiceType="microphone\|mediaPlayback"/);
  assert.match(manifest, /FOREGROUND_SERVICE_MICROPHONE/);
  assert.match(manifest, /FOREGROUND_SERVICE_MEDIA_PLAYBACK/);
  assert.match(manifest.match(/<receiver[^>]*>/)?.[0] ?? '', /android:exported="false"/);
});

test('the host port follows the trust rules of the other two', () => {
  const host = read('android/src/AndroidHost.java');
  assert.match(host, /veyvox\.android\.host\.v1/);
  assert.match(host, /source != page \|\| !ServerAddress\.matches\(origin, view\.getUrl\(\)\)/);
  assert.match(host, /Uri\.parse\(origin\)\)/);
});

test('Android permissions are asked for by a request, never at launch', () => {
  const manifest = read('android/AndroidManifest.xml');
  const activity = read('android/src/VeyvoxActivity.java');
  assert.match(manifest, /android\.permission\.POST_NOTIFICATIONS/);
  assert.match(manifest, /android\.permission\.BLUETOOTH_CONNECT/);
  const launch = activity.slice(activity.indexOf('void onCreate('), activity.indexOf('void onNewIntent('));
  assert.ok(launch.length > 0);
  assert.doesNotMatch(launch, /requestPermissions|permissions\.request/);
});

test('an approved camera or microphone is remembered, and requests wait their turn', () => {
  const activity = read('android/src/VeyvoxActivity.java');
  assert.match(activity, /getSharedPreferences\(APPROVED_MEDIA, MODE_PRIVATE\)\.edit\(\)\.putStringSet\(origin, approved\)/);
  assert.match(activity, /PermissionState\.asksAboutServer\(approved\.contains\(resource\), granted\)/);
  assert.match(activity, /waitingMedia\.add\(request\);\s*nextMedia\(\);/);
  const refuse = activity.slice(activity.indexOf('private void refuseMedia('), activity.indexOf('private void answerMedia('));
  assert.match(refuse, /waitingMedia\.remove\(waiting\)\) waiting\.deny\(\)/);
});

test('another app cannot answer a call by starting the exported Activity', () => {
  const host = read('android/src/AndroidHost.java');
  assert.match(host, /AlertNotifications\.ACCEPT_TOKEN\.equals\(accept\)/);
});

test('Android smoke verifies the actual server-rendered user journeys', () => {
  const smoke = read('test/android-input-smoke.sh');
  assert.match(smoke, /exec node --import tsx src\/index\.ts/);
  assert.match(smoke, /Welcome back!/);
  assert.match(smoke, /fixture" verify/);
});

test('Android screen sharing declares mediaProjection foreground service and API 29+/34+ lifecycle order', () => {
  const manifest = read('android/AndroidManifest.xml');
  const service = read('android/src/ScreenShareService.java');
  const bridge = read('android/src/AndroidScreenShare.java');
  assert.match(manifest, /FOREGROUND_SERVICE_MEDIA_PROJECTION/);
  assert.match(manifest, /android:name="\.ScreenShareService"/);
  assert.match(manifest, /android:foregroundServiceType="mediaProjection"/);
  assert.match(bridge, /veyvox\.android\.screen-share\.v1/);
  assert.match(bridge, /Build\.VERSION_CODES\.Q/);
  assert.match(bridge, /ServerAddress\.isSecureMediaOrigin\(origin\)/);
  assert.ok(service.indexOf('startForeground(') < service.indexOf('getMediaProjection('));
  assert.ok(service.indexOf('registerCallback(') < service.indexOf('createVirtualDisplay('));
  // Android 14 refuses a second createVirtualDisplay: a turned phone resizes the one it has.
  assert.equal(service.match(/createVirtualDisplay\(/g)?.length, 1);
  assert.match(service, /display\.resize\(captureWidth, captureHeight, dpi\)/);
  assert.match(service, /displays\.unregisterDisplayListener\(displayListener\)/);
});

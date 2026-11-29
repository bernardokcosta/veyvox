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

test('Android smoke verifies the actual server-rendered user journeys', () => {
  const smoke = read('test/android-input-smoke.sh');
  assert.match(smoke, /exec node --import tsx src\/index\.ts/);
  assert.match(smoke, /Welcome back!/);
  assert.match(smoke, /fixture" verify/);
});

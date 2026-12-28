import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { isReleaseVersion } from '../../../scripts/versions.mjs';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const read = file => fs.readFileSync(path.join(root, file), 'utf8');
const pkg = JSON.parse(read('package.json'));
const workspace = JSON.parse(read('../../package.json'));
const manifest = read('android/AndroidManifest.xml');
const activity = read('android/src/VeyvoxActivity.java');
const appId = 'io.github.bernardokcosta.veyvox';

const requirements = [
  [pkg.name === '@veyvox/mobile' && pkg.version === workspace.version, 'mobile package version must match the workspace'],
  [isReleaseVersion(pkg.version), 'the version is none that is released'],
  [manifest.includes(`package="${appId}"`), 'Android application ID changed'],
  [manifest.includes('android:name=".VeyvoxActivity"'), 'Android launcher is missing'],
  [manifest.includes('android:windowSoftInputMode="adjustResize"'), 'Android must resize the WebView for the keyboard'],
  [activity.includes('new WebView(this)'), 'the Activity must render the selected web client'],
  [fs.existsSync(path.join(root, 'android/res/drawable/ic_launcher.png')), 'missing Android launcher icon'],
  [read('android/res/drawable-v26/ic_launcher.xml').includes('@drawable/ic_launcher_foreground'), 'missing adaptive icon foreground'],
  [fs.existsSync(path.join(root, 'assets/DMSans-OFL.txt')), 'missing bundled DM Sans license'],
];
const failures = requirements.filter(([passed]) => !passed).map(([, message]) => message);
if (failures.length) throw new Error(failures.join('\n'));
console.log(`mobile check ok (${pkg.version})`);

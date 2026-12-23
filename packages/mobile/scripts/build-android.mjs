import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const pkg = JSON.parse(fs.readFileSync(path.join(root, 'package.json'), 'utf8'));
const outDir = path.join(root, 'dist');
const android = path.join(root, 'android');
const staging = path.join(root, 'target', 'android', 'veyvox-unsigned.apk');
const apkName = `Veyvox-${pkg.version}-android.apk`;
const APP_ID = 'io.github.bernardokcosta.veyvox';
const ACTIVITY = `${APP_ID}.VeyvoxActivity`;
const version = pkg.version.split('.').map(Number);
if (!/^\d+\.\d+\.\d+$/.test(pkg.version) || version.some((value) => value > 255)) {
  throw new Error('APK version requires three numeric components in 0–255');
}
// Keep the same versionCode sequence as the previous Android packager.
const [major, minor, patch] = version;
const versionCode = String(0x01000000 | major << 16 | minor << 8 | patch);
const buildEnv = { ...process.env };
for (const name of ['ANDROID_RELEASE_KEYSTORE_BASE64', 'ANDROID_RELEASE_KEYSTORE_PASSWORD',
  'VEYVOX_APK_KEY_PASSWORD']) {
  delete buildEnv[name];
}

function capture(cmd, args, options = {}) {
  const result = spawnSync(cmd, args, {
    cwd: root,
    stdio: ['ignore', 'pipe', 'pipe'],
    shell: false,
    encoding: 'utf8',
    env: buildEnv,
    ...options,
  });
  if (result.status !== 0) {
    throw new Error(`${cmd} ${args.join(' ')} failed: ${(result.stderr || '').slice(0, 2000)}`);
  }
  return result.stdout;
}

const sdk = process.env.ANDROID_SDK_ROOT ?? process.env.ANDROID_HOME;
if (!sdk) throw new Error('ANDROID_HOME is not set (Android SDK requirement)');
const buildTools = path.join(sdk, 'build-tools', '34.0.0');
const binary = name => path.join(buildTools, process.platform === 'win32' ? `${name}.exe` : name);
const aapt = binary('aapt');
const aapt2 = binary('aapt2');
const apksigner = path.join(buildTools, 'lib', 'apksigner.jar');
const zipalign = binary('zipalign');
const androidJar = path.join(sdk, 'platforms', 'android-34', 'android.jar');
const previewPassword = 'veyvox-dev';
// Free of Android classes, so a plain JVM can run their tests.
const HOST_SOURCES = ['ServerAddress', 'PageReadiness', 'RendererRecovery', 'CallServicePolicy', 'PermissionState'];
const HOST_TESTS = ['ServerAddressTest', 'HostLogicTest'];

function createPreviewKey(directory) {
  const keystore = path.join(directory, 'preview.keystore');
  capture('keytool', [
    '-genkeypair', '-keystore', keystore, '-alias', 'veyvox-dev',
    '-keyalg', 'RSA', '-keysize', '2048', '-validity', '30',
    '-storepass', previewPassword, '-keypass', previewPassword, '-dname', 'CN=Veyvox CI',
  ]);
  return keystore;
}

function buildUnsigned() {
  console.log(`Compiling ${apkName} without release credentials`);
  fs.rmSync(staging, { force: true });
  const temporary = fs.mkdtempSync(path.join(os.tmpdir(), 'veyvox-android-build-'));
  try {
    const sources = path.join(android, 'src');
    const host = path.join(temporary, 'host');
    capture('javac', ['--release', '8', '-d', host,
      ...HOST_SOURCES.map(name => path.join(sources, `${name}.java`)),
      ...HOST_TESTS.map(name => path.join(root, 'test', `${name}.java`))]);
    for (const name of HOST_TESTS) console.log(capture('java', ['-cp', host, `${APP_ID}.${name}`]).trim());

    const classes = path.join(temporary, 'classes');
    const generated = path.join(temporary, 'generated');
    const resources = path.join(temporary, 'resources.zip');
    const unsigned = path.join(temporary, 'veyvox-unaligned.apk');
    capture(aapt2, ['compile', '--dir', path.join(android, 'res'), '-o', resources]);
    capture(aapt2, ['link', '-I', androidJar, '--manifest', path.join(android, 'AndroidManifest.xml'),
      '--java', generated, '-A', path.join(root, 'assets'), '--min-sdk-version', '28',
      '--target-sdk-version', '34', '--version-code', versionCode, '--version-name', pkg.version,
      '-o', unsigned, resources]);
    capture('javac', ['--release', '8', '-classpath', androidJar, '-d', classes,
      path.join(generated, ...APP_ID.split('.'), 'R.java'),
      ...fs.readdirSync(sources).filter(file => file.endsWith('.java')).map(file => path.join(sources, file))]);
    const bytecode = fs.readdirSync(classes, { recursive: true }).filter(file => file.endsWith('.class'));
    capture('java', ['-cp', path.join(buildTools, 'lib', 'd8.jar'), 'com.android.tools.r8.D8',
      '--min-api', '28', '--lib', androidJar, '--output', temporary, ...bytecode.map(file => path.join(classes, file))]);
    capture(aapt, ['add', unsigned, 'classes.dex'], { cwd: temporary });
    fs.mkdirSync(path.dirname(staging), { recursive: true });
    capture(zipalign, ['-p', '-f', '4', unsigned, staging]);
  } finally {
    fs.rmSync(temporary, { recursive: true, force: true });
  }
}

function verifyArtifact(apk) {
  const badging = capture(aapt, ['dump', 'badging', apk]);
  const requireBadging = (matches, what) => {
    if (!matches) throw new Error(`APK verification failed: ${what}.\n${badging.slice(0, 3000)}`);
  };
  const packageLine = badging.match(/^package: name='([^']*)' versionCode='([^']*)' versionName='([^']*)'/m);
  requireBadging(packageLine?.[1] === APP_ID, 'applicationId');
  requireBadging(packageLine?.[2] === versionCode, 'versionCode');
  requireBadging(packageLine?.[3] === pkg.version, 'versionName');
  requireBadging(/^sdkVersion:'28'\r?$/m.test(badging), 'minSdkVersion 28');
  requireBadging(/^targetSdkVersion:'34'\r?$/m.test(badging), 'targetSdkVersion 34');
  requireBadging(/^uses-permission: name='android\.permission\.INTERNET'/m.test(badging), 'INTERNET permission');
  requireBadging(/^uses-permission: name='android\.permission\.CAMERA'/m.test(badging), 'CAMERA permission');
  requireBadging(/^uses-permission: name='android\.permission\.RECORD_AUDIO'/m.test(badging), 'RECORD_AUDIO permission');
  for (const type of ['MICROPHONE', 'MEDIA_PLAYBACK', 'MEDIA_PROJECTION']) {
    requireBadging(badging.includes(`uses-permission: name='android.permission.FOREGROUND_SERVICE_${type}'`),
      `FOREGROUND_SERVICE_${type} permission`);
  }
  requireBadging(badging.match(/^launchable-activity: name='([^']+)'/m)?.[1] === ACTIVITY, 'WebView launcher activity');
  const manifest = capture(aapt, ['dump', 'xmltree', apk, 'AndroidManifest.xml']);
  requireBadging(/android:hasCode\([^)]*\)=\(type 0x12\)0xffffffff\b/.test(manifest), 'Android loads the Activity bytecode');
  const zipEntries = new Set(capture(aapt, ['list', apk]).split(/\r?\n/));
  requireBadging(zipEntries.has('classes.dex'), 'Android Activity bytecode');
  console.log(capture('java', ['-jar', apksigner, 'verify', '--print-certs', apk]).split('\n').slice(0, 4).join('\n'));
}

function signArtifact() {
  if (!fs.statSync(staging, { throwIfNoEntry: false })?.size) throw new Error('No unsigned APK; build first');
  const isTag = process.env.GITHUB_REF_TYPE === 'tag';
  const password = isTag ? process.env.ANDROID_RELEASE_KEYSTORE_PASSWORD : previewPassword;
  const encoded = isTag ? process.env.ANDROID_RELEASE_KEYSTORE_BASE64 : undefined;
  if (isTag && (!encoded || !password)) throw new Error('Tag signing requires both dedicated Android keystore secrets');
  const temporary = fs.mkdtempSync(path.join(os.tmpdir(), 'veyvox-android-sign-'));
  try {
    const keystore = isTag ? path.join(temporary, 'release.keystore') : createPreviewKey(temporary);
    if (encoded) fs.writeFileSync(keystore, Buffer.from(encoded, 'base64'), { mode: 0o600 });
    const signed = path.join(temporary, apkName);
    capture('java', ['-jar', apksigner, 'sign', '--ks', keystore,
      '--ks-pass', 'env:VEYVOX_APK_KEY_PASSWORD', '--out', signed, staging], {
      env: { ...buildEnv, VEYVOX_APK_KEY_PASSWORD: password },
    });
    verifyArtifact(signed);
    const contents = fs.readFileSync(signed);
    const digest = createHash('sha256').update(contents).digest('hex');
    fs.mkdirSync(outDir, { recursive: true });
    const target = path.join(outDir, apkName);
    fs.writeFileSync(target, contents);
    fs.writeFileSync(`${target}.sha256`, `${digest}  ${apkName}\n`);
    console.log(`Built ${apkName} (${contents.length} bytes), sha256: ${digest}`);
  } finally {
    fs.rmSync(temporary, { recursive: true, force: true });
  }
}

const [mode, ...extra] = process.argv.slice(2);
if (extra.length || (mode && mode !== '--build' && mode !== '--sign')) throw new Error('Expected --build or --sign');
if (mode !== '--sign') buildUnsigned();
if (mode !== '--build') signArtifact();

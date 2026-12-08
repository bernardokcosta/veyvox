import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const pkg = JSON.parse(fs.readFileSync(path.join(root, 'package.json'), 'utf8'));
const outDir = path.join(root, 'dist');
const cargoTarget = path.join(root, 'target');
const cargoApk = path.join(cargoTarget, 'release', 'apk', 'veyvox_mobile.apk');
const staging = path.join(path.dirname(cargoApk), 'veyvox-input-unsigned.apk');
const apkName = `Veyvox-${pkg.version}-android.apk`;
const APP_ID = 'io.github.bernardokcosta.veyvox';
const ACTIVITY = `${APP_ID}.VeyvoxActivity`;
const buildEnv = { ...process.env };
for (const name of ['ANDROID_RELEASE_KEYSTORE_BASE64', 'ANDROID_RELEASE_KEYSTORE_PASSWORD',
  'CARGO_APK_RELEASE_KEYSTORE', 'CARGO_APK_RELEASE_KEYSTORE_PASSWORD', 'VEYVOX_APK_KEY_PASSWORD']) {
  delete buildEnv[name];
}

function run(cmd, args, options = {}) {
  const result = spawnSync(cmd, args, {
    cwd: root,
    stdio: 'inherit',
    env: buildEnv,
    ...options,
  });
  return result.status === 0;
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

function latestBuildTool(binary) {
  const home = process.env.ANDROID_SDK_ROOT ?? process.env.ANDROID_HOME;
  if (!home) throw new Error('ANDROID_HOME is not set (Android SDK requirement)');
  const tools = path.join(home, 'build-tools');
  const versions = fs.readdirSync(tools).filter((v) => fs.existsSync(path.join(tools, v, binary)));
  if (!versions.length) throw new Error(`no Android build-tools ${binary} found under ${tools}`);
  versions.sort();
  return path.join(tools, versions[versions.length - 1], binary);
}

const aapt = latestBuildTool(process.platform === 'win32' ? 'aapt.exe' : 'aapt');
const buildTools = path.dirname(aapt);
const apksigner = path.join(buildTools, 'lib', 'apksigner.jar');
const zipalign = path.join(buildTools, process.platform === 'win32' ? 'zipalign.exe' : 'zipalign');
const androidJar = path.resolve(buildTools, '../../platforms/android-34/android.jar');
const previewPassword = 'veyvox-dev';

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
  if (!run('cargo', ['test', '--locked'])) throw new Error('cargo test failed');
  capture('cargo', ['apk', 'version']);
  const temporary = fs.mkdtempSync(path.join(os.tmpdir(), 'veyvox-android-build-'));
  try {
    // cargo-apk 0.10 needs a key to complete, even though we consume only
    // its unsigned staging file. Never give it the release key.
    const buildKey = createPreviewKey(temporary);
    if (!run('cargo', ['apk', 'build', '--release', '--lib', '-p', 'veyvox-mobile', '--target-dir', cargoTarget], {
      env: { ...buildEnv, CARGO_APK_RELEASE_KEYSTORE: buildKey, CARGO_APK_RELEASE_KEYSTORE_PASSWORD: previewPassword },
    })) throw new Error('cargo apk build failed');
    const classes = path.join(temporary, 'classes');
    fs.mkdirSync(classes);
    capture('javac', ['--release', '8', '-classpath', androidJar, '-d', classes, path.join(root, 'android/src/VeyvoxActivity.java')]);
    const activityClass = path.join(classes, ...ACTIVITY.split('.')) + '.class';
    capture('java', ['-cp', path.join(buildTools, 'lib', 'd8.jar'), 'com.android.tools.r8.D8',
      '--min-api', '28', '--lib', androidJar, '--output', temporary, activityClass]);
    const unsigned = path.join(temporary, 'veyvox-unaligned.apk');
    fs.copyFileSync(path.join(path.dirname(cargoApk), 'veyvox_mobile-unaligned.apk'), unsigned);
    capture(aapt, ['add', unsigned, 'classes.dex'], { cwd: temporary });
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
  const packageLine = badging.match(/^package: name='([^']*)' .*\bversionName='([^']*)'/m);
  requireBadging(packageLine?.[1] === APP_ID, 'applicationId');
  requireBadging(packageLine?.[2] === pkg.version, 'versionName');
  requireBadging(/^sdkVersion:'28'\r?$/m.test(badging), 'minSdkVersion 28');
  requireBadging(/^targetSdkVersion:'34'\r?$/m.test(badging), 'targetSdkVersion 34');
  requireBadging(/^uses-permission: name='android\.permission\.INTERNET'/m.test(badging), 'INTERNET permission');
  requireBadging(badging.match(/^launchable-activity: name='([^']+)'/m)?.[1] === ACTIVITY, 'launchable text activity');
  const manifest = capture(aapt, ['dump', 'xmltree', apk, 'AndroidManifest.xml']);
  requireBadging(/android:hasCode\([^)]*\)=\(type 0x12\)0xffffffff\b/.test(manifest), 'Android loads the Activity bytecode');
  const zipEntries = new Set(capture(aapt, ['list', apk]).split(/\r?\n/));
  requireBadging(zipEntries.has('classes.dex'), 'Android text editor bytecode');
  for (const abi of ['arm64-v8a', 'armeabi-v7a', 'x86_64']) {
    requireBadging(zipEntries.has(`lib/${abi}/libveyvox_mobile.so`), `Veyvox native library for ${abi}`);
  }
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

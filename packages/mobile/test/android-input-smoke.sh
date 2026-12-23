#!/usr/bin/env bash
set -Eeuo pipefail

app=io.github.bernardokcosta.veyvox
temporary=$(mktemp -d)
evidence="${RUNNER_TEMP:-/tmp}"
port=38129
address="http://127.0.0.1:$port"
fixture=packages/mobile/test/android-input-fixture.mjs
screen_width=432
# Serve the probe under /api, outside Workbox's navigation fallback. These
# files are present only in the disposable build used by the emulator.
mkdir -p packages/web/dist/api
for probe in android-media-probe.html android-media-probe.js; do
  test ! -e "packages/web/dist/api/$probe"
  cp "packages/mobile/test/$probe" "packages/web/dist/api/$probe"
done

(cd packages/server && NODE_ENV=test HOST=127.0.0.1 PORT="$port" PUBLIC_ORIGIN="$address" \
  JWT_SECRET="$(node -e 'process.stdout.write(require("node:crypto").randomBytes(32).toString("hex"))')" \
  DB_PATH="$temporary/android.sqlite" UPLOAD_DIR="$temporary/uploads" \
  REGISTRATION_OPEN=true BACKUP_DISABLED=true TRUSTED_PROXY_HOPS=0 \
  exec node --import tsx src/index.ts) >"$temporary/server.log" 2>&1 &
server=$!
node packages/mobile/test/android-origin-fixture.mjs "$temporary/unexpected-origin" >"$temporary/origin.log" 2>&1 &
origin_fixture=$!
trap 'kill "$server" "$origin_fixture" 2>/dev/null || true; for reversed in "$port" 38131 38132; do adb reverse --remove "tcp:$reversed" 2>/dev/null || true; done; rm -f packages/web/dist/api/android-media-probe.html packages/web/dist/api/android-media-probe.js; rm -rf -- "$temporary"' EXIT
trap 'echo "Android WebView smoke failed at line $LINENO: $BASH_COMMAND" >&2; tail -35 "$temporary/server.log"; adb logcat -d | grep -E "AndroidRuntime|Veyvox|chromium|AudioRecord|AudioFlinger|AudioPolicy|FATAL EXCEPTION" | tail -150 || true; adb exec-out screencap -p > "$evidence/veyvox-android-failure.png" || true; adb exec-out cat /sdcard/veyvox-window.xml > "$evidence/veyvox-android-failure.xml" || true' ERR

curl --retry 25 --retry-delay 1 --retry-connrefused --fail --silent --show-error "$address/api/health" >/dev/null
curl --fail --silent --show-error "$address/api/android-media-probe.html" | grep -F 'Test camera and microphone' >/dev/null
node "$fixture" seed "$address" "$temporary/seed.json"
adb reverse "tcp:$port" "tcp:$port"
adb reverse tcp:38131 tcp:38131
adb reverse tcp:38132 tcp:38132
adb shell wm size "${screen_width}x840"
adb shell wm density 160
adb shell settings put secure show_ime_with_hard_keyboard 1
adb logcat -c
adb shell am start -W -n "$app/.VeyvoxActivity"

dump_window() {
  adb shell uiautomator dump /sdcard/veyvox-window.xml >/dev/null
  adb exec-out cat /sdcard/veyvox-window.xml
}

find_node() {
  local target=$1
  shift
  local point
  for _ in {1..8}; do
    if point=$(dump_window | python3 -c '
import re, sys, xml.etree.ElementTree as xml

mode, value = sys.argv[1:]
try:
    nodes = list(xml.fromstring(sys.stdin.read()).iter("node"))
except xml.ParseError:
    sys.exit(1)
for node in nodes:
    text = node.get("text", "")
    description = node.get("content-desc", "")
    field = node.get("class") == "android.widget.EditText"
    if mode == "resource":
        matched = node.get("resource-id") == value
    elif mode == "text":
        matched = value.casefold() in (text.casefold(), description.casefold())
    elif mode == "contains":
        matched = value in text or value in description
    elif mode == "field":
        matched = field and node.get("password") == value and node.get("enabled") == "true"
    elif mode == "field-text":
        matched = field and text == value
    elif mode in ("web-file", "confirm-file"):
        matched = node.get("package") == "io.github.bernardokcosta.veyvox" and (value in text or value in description)
        if mode == "confirm-file":
            if matched:
                print("already-selected")
                break
            matched = node.get("package", "").endswith(".documentsui") and text.casefold() == "open"
    else:
        sys.exit(1)
    if matched:
        x1, y1, x2, y2 = map(int, re.findall(r"\d+", node.get("bounds", "")))
        if x2 > x1 and y2 > y1:
            print((x1 + x2) // 2, (y1 + y2) // 2)
            break
else:
    sys.exit(1)
' "$@"); then
      if [[ "$target" == tap && "$point" != already-selected ]]; then
        local x y
        read -r x y <<< "$point"
        adb shell input tap "$x" "$y"
      elif [[ "$target" == point ]]; then
        printf '%s\n' "$point"
      fi
      return
    fi
  done
  echo "Could not find Android node: $*" >&2
  return 1
}

find_node tap resource "$app:id/server_address"
adb shell input text "$address"
adb shell input keycombination 113 29
adb shell input keycombination 113 31
adb shell input keycombination 113 29
adb shell input keyevent 67
if dump_window | grep -F "text=\"$address\"" >/dev/null; then
  echo 'The server address was not cleared' >&2
  exit 1
fi
adb shell input keycombination 113 50
find_node check field-text "$address"
adb shell settings put system accelerometer_rotation 0
adb shell settings put system user_rotation 1
find_node check field-text "$address"
adb shell settings put system user_rotation 0
find_node check field-text "$address"
find_node tap text 'Connect'

# These controls exist in the deployed Veyvox web bundle, not in the Activity.
find_node check text 'Welcome back!'
find_node tap field false
adb shell input text android_preview
find_node tap field true
adb shell input text apk-test-only-password
find_node tap text 'Log In'
# Notifications: Android's own dialog, once, and only after signing in.
find_node tap resource com.android.permissioncontroller:id/permission_deny_button

find_node check text 'Spaces'
find_node tap contains 'android-smoke'
find_node check contains 'Fixture came from Veyvox'
find_node tap field false
adb shell input text 'Message%ssent%sfrom%sAndroid'
point=$(find_node point field-text 'Message sent from Android')
read -r _ composer_y <<< "$point"
adb exec-out screencap -p > "$evidence/veyvox-android-input.png"
# The WebView does not expose the dynamically inserted send icon in the
# accessibility dump while the IME is open. Tap its observed position on the
# fixed-width fixture, aligned with the composer rather than a fixed height.
adb shell input tap "$((screen_width - 37))" "$composer_y"
for _ in {1..8}; do
  if node "$fixture" verify "$address" "$temporary/seed.json" 2>"$temporary/message-check.log"; then break; fi
  sleep 0.5
done
test ! -s "$temporary/message-check.log"

printf 'File selected through Android DocumentsUI\n' > "$temporary/veyvox-preview.txt"
adb push "$temporary/veyvox-preview.txt" /sdcard/Download/veyvox-preview.txt
find_node tap text 'Attach file'
find_node tap text 'Show roots'
find_node tap text 'Downloads'
find_node tap text 'veyvox-preview.txt'
# DocumentsUI may already be closing. Decide whether to confirm or continue
# from the same window snapshot instead of sampling the activity separately.
find_node tap confirm-file 'veyvox-preview.txt'
find_node check web-file 'veyvox-preview.txt'
find_node tap contains 'Device permissions check'
find_node tap text 'Test camera and microphone'
# Android's dialogs are the only ones: they also answer for this server.
find_node tap text 'While using the app'
find_node tap text 'While using the app'
find_node check text 'Camera and microphone captured'

# Every permission was answered: a new launch asks for none of them again.
adb shell am force-stop "$app"
adb shell am start -W -n "$app/.VeyvoxActivity"
find_node check text 'Spaces'
find_node tap contains 'android-smoke'
find_node tap contains 'Device permissions check'
find_node tap text 'Test camera and microphone'
find_node check text 'Camera and microphone captured'
echo 'Confirmed real Veyvox mobile navigation, login, clipboard, chat, file selection and WebView device capture on Android'

adb shell pm clear "$app"
adb shell am start -W -n "$app/.VeyvoxActivity"
find_node tap resource "$app:id/server_address"
adb shell input text 'http://127.0.0.1:38131'
find_node tap text 'Connect'
find_node check text 'Android origin checks'
find_node tap contains 'Untrusted file selection'
adb shell dumpsys activity activities | grep -E "ResumedActivity:.*$app/"
find_node tap text 'Try cross-origin POST'
find_node check text 'Could not connect'
find_node tap text 'Try again'
find_node tap text 'Try same-origin POST'
find_node check text 'Could not connect'
find_node tap text 'Try again'
find_node tap text 'Try off-origin redirect'
find_node check text 'Could not connect'
test ! -e "$temporary/unexpected-origin"
echo 'Confirmed the shell denies iframe file picking and blocks off-origin document navigation'

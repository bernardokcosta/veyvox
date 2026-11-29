#!/usr/bin/env bash
set -Eeuo pipefail

app=io.github.bernardokcosta.veyvox
temporary=$(mktemp -d)
evidence="${RUNNER_TEMP:-/tmp}"
port=38129
address="http://127.0.0.1:$port"
fixture=packages/mobile/test/android-input-fixture.mjs
# These files are copied only into the disposable build output used by the
# emulator to exercise actual WebView capture, not into the shipped web bundle.
for probe in android-media-probe.html android-media-probe.js; do
  test ! -e "packages/web/dist/$probe"
  cp "packages/mobile/test/$probe" "packages/web/dist/$probe"
done

(cd packages/server && NODE_ENV=test HOST=127.0.0.1 PORT="$port" PUBLIC_ORIGIN="$address" \
  JWT_SECRET="$(node -e 'process.stdout.write(require("node:crypto").randomBytes(32).toString("hex"))')" \
  DB_PATH="$temporary/android.sqlite" UPLOAD_DIR="$temporary/uploads" \
  REGISTRATION_OPEN=true BACKUP_DISABLED=true TRUSTED_PROXY_HOPS=0 \
  exec node --import tsx src/index.ts) >"$temporary/server.log" 2>&1 &
server=$!
trap 'kill "$server" 2>/dev/null || true; adb reverse --remove "tcp:$port" 2>/dev/null || true; rm -f packages/web/dist/android-media-probe.html packages/web/dist/android-media-probe.js; rm -rf -- "$temporary"' EXIT
trap 'echo "Android WebView smoke failed at line $LINENO: $BASH_COMMAND" >&2; tail -35 "$temporary/server.log"; adb logcat -d -t 250 | grep -E "AndroidRuntime|Veyvox|chromium|FATAL EXCEPTION" || true; adb exec-out screencap -p > "$evidence/veyvox-android-failure.png" || true; adb exec-out cat /sdcard/veyvox-window.xml > "$evidence/veyvox-android-failure.xml" || true' ERR

curl --retry 25 --retry-delay 1 --retry-connrefused --fail --silent --show-error "$address/api/health" >/dev/null
node "$fixture" seed "$address" "$temporary/seed.json"
adb reverse "tcp:$port" "tcp:$port"
adb shell wm size 432x840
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
        matched = text == value or description == value
    elif mode == "contains":
        matched = value in text or value in description
    elif mode == "field":
        matched = field and node.get("password") == value and node.get("enabled") == "true"
    elif mode == "field-text":
        matched = field and text == value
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
      if [[ "$target" == tap ]]; then
        local x y
        read -r x y <<< "$point"
        adb shell input tap "$x" "$y"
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
find_node tap text 'Connect'

# These controls exist in the deployed Veyvox web bundle, not in the Activity.
find_node check text 'Welcome back!'
find_node tap field false
adb shell input text android_preview
find_node tap field true
adb shell input text apk-test-only-password
find_node tap text 'Log In'

find_node check text 'Spaces'
find_node tap contains 'android-smoke'
find_node check contains 'Fixture came from Veyvox'
find_node tap field false
adb shell input text 'Message%ssent%sfrom%sAndroid'
find_node check field-text 'Message sent from Android'
adb exec-out screencap -p > "$evidence/veyvox-android-input.png"
# Android's accessibility subtree can lag behind dynamically shown controls
# while the IME is open. Enter exercises Veyvox's real keyboard submit path.
adb shell input keyevent 66
find_node check contains 'Message sent from Android'
node "$fixture" verify "$address" "$temporary/seed.json"

if adb shell dumpsys input_method | grep -F 'mInputShown=true' >/dev/null; then
  adb shell input keyevent 4  # dismiss the keyboard
fi
adb shell input keyevent 4  # the web screen returns to Spaces
find_node check text 'Spaces'
find_node tap contains 'android-smoke'
find_node tap contains 'Device permissions check'
find_node tap text 'Test camera and microphone'
find_node tap text 'Allow'
find_node tap text 'While using the app'
find_node tap text 'While using the app'
find_node check text 'Camera and microphone captured'
echo 'Confirmed real Veyvox mobile navigation, login, clipboard, chat and WebView device capture on Android'

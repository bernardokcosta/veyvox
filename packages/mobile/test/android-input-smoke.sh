#!/usr/bin/env bash
set -Eeuo pipefail

app=io.github.bernardokcosta.veyvox
temporary=$(mktemp -d)
node packages/mobile/test/android-input-fixture.mjs "$temporary/login" >"$temporary/port" &
fixture=$!
trap 'kill "$fixture" 2>/dev/null || true' EXIT
trap 'echo "Android input smoke failed at line $LINENO: $BASH_COMMAND" >&2; adb logcat -d -t 250 | grep -E "AndroidRuntime|Veyvox|RustStdoutStderr|FATAL EXCEPTION" || true; adb exec-out screencap -p > "${RUNNER_TEMP:-/tmp}/veyvox-android-input.png" || true' ERR

for _ in {1..20}; do
  if [[ -s "$temporary/port" ]]; then break; fi
  sleep 0.25
done
port=$(cat "$temporary/port")
adb reverse "tcp:$port" "tcp:$port"
adb shell wm size 800x1280
adb shell wm density 160
adb logcat -c
adb shell am start -W -n "$app/.VeyvoxActivity"
for _ in {1..20}; do
  if adb shell pidof "$app" && adb shell dumpsys activity activities | grep -E "ResumedActivity:.*${app}/"; then break; fi
  sleep 0.5
done
adb shell pidof "$app"

dump_window() {
  adb shell uiautomator dump /sdcard/veyvox-window.xml >/dev/null
  adb shell cat /sdcard/veyvox-window.xml
}

tap_rendered_control() {
  # Rust renders on a native surface. Find the control by its fill along a
  # vertical scan line clear of the label, within the expected screen region.
  local point x y
  for _ in {1..6}; do
    adb exec-out screencap >"$temporary/screen.rgba"
    if point=$(python3 - "$temporary/screen.rgba" "$@" <<'PY'
import pathlib, struct, sys

data = pathlib.Path(sys.argv[1]).read_bytes()
width, height, _ = struct.unpack_from("<III", data)
start = len(data) - width * height * 4
red, green, blue, index, column, top, bottom = map(int, sys.argv[2:])
x = width * column // 100
groups = []
for y in range(height * top // 100, height * bottom // 100):
    offset = start + (y * width + x) * 4
    if all(abs(a - b) <= 3 for a, b in zip(data[offset:offset+3], (red, green, blue))):
        if groups and groups[-1][-1] + 1 == y:
            groups[-1].append(y)
        else:
            groups.append([y])
groups = [group for group in groups if len(group) >= 9]
if index >= len(groups):
    sys.exit(1)
group = groups[index]
print(x, group[len(group) // 2])
PY
    ); then
      read -r x y <<< "$point"
      adb shell input tap "$x" "$y"
      return
    fi
    sleep 0.5
  done
  echo "Did not find the expected rendered control ($*)" >&2
  return 1
}

tap_onboarding_control() {
  tap_rendered_control "$@" 40 0 100
}

expect_editor() {
  dump_window | python3 -c '
import sys, xml.etree.ElementTree as xml
assert any(
    node.get("content-desc") == sys.argv[1]
    and node.get("class") == "android.widget.EditText"
    and node.get("focused") == "true"
    for node in xml.fromstring(sys.stdin.read()).iter("node")
), f"Expected a visible, focused EditText for {sys.argv[1]}"
' "$1"
}

confirm_editor() {
  local point x y
  point=$(dump_window | python3 -c '
import re, sys, xml.etree.ElementTree as xml
root = xml.fromstring(sys.stdin.read())
button = next(node for node in root.iter("node") if node.get("resource-id") == "android:id/button1")
x1, y1, x2, y2 = map(int, re.findall(r"\d+", button.get("bounds")))
print((x1+x2)//2, (y1+y2)//2)
')
  read -r x y <<< "$point"
  adb shell input tap "$x" "$y"
  sleep 0.6
}

tap_onboarding_control 17 17 24 0
expect_editor 'Server address'
address="http://127.0.0.1:$port"
adb shell input text "$address"
dump_window | grep -qF "text=\"$address\""
# Copy with Android's EditText, delete its contents, then paste the clipboard.
adb shell input keycombination 113 29
adb shell input keycombination 113 31
adb shell input keycombination 113 29
adb shell input keyevent 67
if dump_window | grep -qF "text=\"$address\""; then
  echo 'Selecting and clearing the field did not work' >&2
  exit 1
fi
adb shell input keycombination 113 50
dump_window | grep -qF "text=\"$address\""
confirm_editor
tap_onboarding_control 124 108 246 0

tap_onboarding_control 17 17 24 0
expect_editor 'Username'
adb shell input text preview_user
confirm_editor
tap_onboarding_control 17 17 24 1
expect_editor 'Password'
adb shell input text apk-smoke-text
confirm_editor
tap_onboarding_control 124 108 246 0
for _ in {1..20}; do
  if [[ -s "$temporary/login" ]]; then break; fi
  sleep 0.5
done
cat "$temporary/login"
sleep 1

# The left-aligned third bottom tab is You. Friends is the second action
# below the non-admin profile; the field is the first dark input in Friends.
tap_rendered_control 60 60 60 0 34 95 100
tap_rendered_control 60 60 60 1 40 0 20
tap_rendered_control 10 10 10 0 16 0 12
expect_editor 'Username'
adb shell input text smoke_friend
confirm_editor
tap_rendered_control 10 10 10 0 16 0 12
dump_window | grep -qF 'text="smoke_friend"'
echo 'Confirmed server, username, password and a post-login input through Android and Rust'

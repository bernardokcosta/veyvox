#!/usr/bin/env bash
# Tries the app that is installed in an emulator, as somebody who uses it: against a real server,
# and through what a screen reader is told, as the app draws everything itself.
#
# Usage: crates/android/tests/smoke.sh, from the folder of the repository. It needs adb, Node,
# Python and target/debug/veyvox, or another server in VEYVOX_SERVER.
set -Eeuo pipefail

app=io.github.bernardokcosta.veyvox
port=38129
address="http://127.0.0.1:$port"
server_program=${VEYVOX_SERVER:-target/debug/veyvox}
python=${PYTHON3:-python3}
evidence="${RUNNER_TEMP:-/tmp}"
temporary=$(mktemp -d)
seed="$temporary/seed.json"

fixture() {
  local mode=$1
  shift
  node crates/android/tests/fixture.mjs "$mode" "$address" "$seed" "$@"
}

(
  JWT_SECRET=$(node -e 'process.stdout.write(require("node:crypto").randomBytes(32).toString("hex"))')
  export JWT_SECRET HOST=127.0.0.1 PORT="$port" PUBLIC_ORIGIN="$address"
  export DB_PATH="$temporary/veyvox.db" UPLOAD_DIR="$temporary/uploads"
  export VEYVOX_UPDATE_CHECK=false REGISTRATION_OPEN=true BACKUP_DISABLED=true
  exec "$server_program"
) >"$temporary/server.log" 2>&1 &
server=$!

finish() {
  kill "$server" 2>/dev/null || true
  wait "$server" 2>/dev/null || true
  adb reverse --remove "tcp:$port" 2>/dev/null || true
  rm -rf -- "$temporary"
}

complain() {
  echo "Failed at line $1: $2" >&2
  tail -20 "$temporary/server.log" >&2 || true
  adb logcat -d -s Veyvox:V AndroidRuntime:E DEBUG:F libc:F | tail -80 >&2 || true
  adb exec-out screencap -p >"$evidence/veyvox-android-failure.png" || true
  cp "$temporary/window.xml" "$evidence/veyvox-android-failure.xml" || true
}

trap finish EXIT
trap 'complain "$LINENO" "$BASH_COMMAND"' ERR

# Where the first part of the screen is that has this name, or this in its name. A second
# word says what it has to be, such as "Button".
place() {
  adb shell uiautomator dump /sdcard/veyvox-window.xml >/dev/null
  adb exec-out cat /sdcard/veyvox-window.xml >"$temporary/window.xml"
  "$python" -c '
import re, sys, xml.etree.ElementTree as xml

file, wanted, kind = sys.argv[1:]
wanted = wanted.casefold()
found = {}
for node in xml.parse(file).getroot().iter("node"):
    names = [node.get(name, "").casefold() for name in ("text", "content-desc")]
    left, top, right, bottom = map(int, re.findall(r"\d+", node.get("bounds")))
    if right > left and bottom > top and any(wanted in name for name in names) \
            and node.get("class", "").endswith(kind):
        # One with just this name goes first, and what can be used before its label.
        rank = (wanted in names, node.get("focusable") == "true")
        found.setdefault(rank, ((left + right) // 2, (top + bottom) // 2))
if not found:
    sys.exit(1)
print(*found[max(found)])
' "$temporary/window.xml" "$1" "${2:-}"
}

see() {
  local point
  for _ in {1..12}; do
    if point=$(place "$@"); then
      printf '%s\n' "$point"
      return
    fi
    sleep 0.5
  done
  echo "\"$1\" is not on the screen" >&2
  return 1
}

touch_it() {
  local point
  point=$(see "$@")
  # shellcheck disable=SC2086 # two numbers
  adb shell input tap $point
}

# Asks the server until it agrees.
expect_sent() {
  for _ in {1..20}; do
    if fixture sent "$1" 2>/dev/null; then
      return
    fi
    sleep 0.5
  done
  fixture sent "$1"
}

curl --retry 25 --retry-delay 1 --retry-connrefused --fail --silent --show-error \
  --output /dev/null "$address/api/health"
fixture seed
adb reverse "tcp:$port" "tcp:$port"
adb shell settings put secure show_ime_with_hard_keyboard 1
# What was open before goes away first, or Android ends the new start together with it.
adb shell am force-stop "$app"
adb shell input keyevent HOME
adb shell pm clear "$app"
# The keyboard of a new emulator asks for the contacts, on top of the first field.
adb shell pm grant com.android.inputmethod.latin android.permission.READ_CONTACTS 2>/dev/null || true
adb logcat -c
adb shell am start -W -n "$app/.VeyvoxActivity"

touch_it 'Instance URL'
adb shell input text "$address"
touch_it 'Connect'

see 'Before you go on' >/dev/null
adb exec-out screencap -p >"$evidence/veyvox-android-terms.png"
touch_it 'I am at least 18 years old'
touch_it 'I have read and accept the Terms of Use'
touch_it 'Continue' Button
see 'Welcome back!' >/dev/null
touch_it 'Username'
adb shell input text alice
touch_it 'Password'
adb shell input text only-for-this-test
adb shell input keyevent ENTER
# Android's own question, once, and only for somebody who is signed in.
touch_it 'Allow'

touch_it 'Spaces'
touch_it 'Garden Club'
touch_it 'plants'
see 'The roses are out' >/dev/null
fixture say 'And the tulips'
see 'And the tulips' >/dev/null

touch_it 'Send message' EditText
adb shell input text 'From%sa%sphone'
adb shell settings put system accelerometer_rotation 0
adb shell settings put system user_rotation 1
see 'From a phone' >/dev/null
adb shell settings put system user_rotation 0
see 'From a phone' >/dev/null
adb exec-out screencap -p >"$evidence/veyvox-android-chat.png"
adb shell input keyevent ENTER
expect_sent 'From a phone'

printf 'Water them on Friday\n' >"$temporary/garden.txt"
adb push "$temporary/garden.txt" /sdcard/Download/garden.txt
touch_it 'Attach file'
# Android's own window for this shows its list before it can be touched.
for _ in 1 2 3; do
  touch_it 'Show roots'
  sleep 2
  touch_it 'Downloads'
  sleep 2
  if place 'garden.txt' >/dev/null; then
    break
  fi
done
touch_it 'garden.txt'
see 'Remove attachment' >/dev/null
touch_it 'Send message' Button
expect_sent 'garden.txt'

# Whoever comes back is still signed in and is asked nothing.
adb shell am force-stop "$app"
adb shell am start -W -n "$app/.VeyvoxActivity"
touch_it 'Spaces'
touch_it 'Garden Club'
see 'plants' >/dev/null

if adb logcat -d -s AndroidRuntime:E DEBUG:F | grep -F "$app"; then
  echo 'The app crashed' >&2
  exit 1
fi
echo 'Signed in, read, wrote and sent a file on Android'

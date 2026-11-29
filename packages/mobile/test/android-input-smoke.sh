#!/usr/bin/env bash
set -euo pipefail

app=io.github.bernardokcosta.veyvox
adb shell wm size 800x1280
adb shell wm density 160
adb shell am start -W -n "$app/.VeyvoxActivity"
adb shell pidof "$app"
adb shell dumpsys activity activities | grep -E "ResumedActivity:.*${app}/"

dump_window() {
  adb shell uiautomator dump /sdcard/veyvox-window.xml >/dev/null
  adb shell cat /sdcard/veyvox-window.xml
}

# The egui onboarding card is centred; allow for system bar heights and font metrics.
opened=false
for y in 640 616 664 592; do
  adb shell input tap 400 "$y"
  if dump_window | grep -q 'class="android.widget.EditText"'; then
    opened=true
    break
  fi
done
"$opened"

address=veyvox-input-smoke.example
adb shell input text "$address"
dump_window | grep -F "text=\"$address\""
# Copy with Android's EditText, delete its contents, then paste the clipboard.
adb shell input keycombination 113 29
adb shell input keycombination 113 31
adb shell input keyevent 67
if dump_window | grep -qF "text=\"$address\""; then
  echo 'Selecting and clearing the field did not work' >&2
  exit 1
fi
adb shell input keycombination 113 50
dump_window | grep -F "text=\"$address\""
adb shell input keyevent 66
adb shell pidof "$app"

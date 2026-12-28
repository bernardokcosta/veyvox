# Veyvox Android

This app loads the selected server's Veyvox mobile web client in Android
System WebView. The UI and call behavior live in `packages/web`; the Activity
handles the instance picker, Android insets and platform permissions.

Use JDK 17, Android SDK platform 34, and build tools 34.0.0:

```bash
pnpm --filter @veyvox/mobile build:apk
```

The signed preview and SHA-256 sidecar are written to `packages/mobile/dist/`.
See [the subsystem spec](../../docs/systems/mobile-native.md) for packaging,
security boundaries and emulator validation.

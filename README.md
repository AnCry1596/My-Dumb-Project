# SmartDoor

SmartDoor is an ESP32 door-alarm monitor with a Rust (`axum`) backend, Vite + React web dashboard, native Android (Kotlin/Compose) and iOS (SwiftUI/`xtool`) apps, MongoDB persistence, multi-channel push notifications, Owner/Shared device access control, and real-time WebSocket communication.

## Architecture

- **`backend/`** — Rust (`axum`, `tokio`, `mongodb`, `web-push-native`)
  - Dual auth: `HttpOnly` JWT session cookie for browsers + `Authorization: Bearer <jwt>` for mobile apps (compatible with existing `users` bcrypt hashes)
  - Device management, recurring weekly schedules, temporary overrides, and **Owner / Shared** roles (`viewer` & `controller`)
  - Real-time ESP32 WebSocket endpoint at `/ws/device` (pairing claim, token auth, live state push, door events, ping/pong heartbeat, and grace-period offline/back-online alerts)
  - Real-time user notification WebSocket at `/ws/user` (pushes `alarm`, `offline`, `online`, and `test` events to connected mobile apps instantly)
  - Multi-channel push delivery: live `/ws/user` WebSocket + browser Web Push (VAPID) + optional native APNs (HTTP/2) and FCM (HTTP v1)
  - Serves built Vite static files via `FRONTEND_DIST` for single-binary self-hosting behind Caddy
- **`frontend/`** — Vite + React 19 + TypeScript + Tailwind CSS v4 + React Router + PWA manifest
  - Live door event logs across owned and shared devices (`/`)
  - Device management, pairing codes, alarm controls, weekly schedule editor, and per-device sharing panel (`/devices`)
  - Web Push notification subscription (`/sw.js`)
- **`android/`** — Native Android app (Kotlin + Jetpack Compose + Material 3)
  - Full feature parity (Logs, Devices, Owner/Shared access management, Weekly Schedules, Settings)
  - Persistent background Foreground Service (`AlertSocketService`) connected to `/ws/user` with auto-start on boot and high-priority alarm notifications (works out of the box without Firebase)
- **`ios/`** — Native iOS app (Swift 6 + SwiftUI, built on Linux/WSL with `xtool`)
  - Full feature parity (Logs, Devices, Owner/Shared access management, Weekly Schedules, Settings)
  - Keychain session storage, live `/ws/user` WebSocket notifications + `BGAppRefreshTask` fallback, and ready-to-enable APNs registration (`Resources/SmartDoor-APNs.entitlements`) for paid Apple Developer accounts
- **`esp32/`** — Arduino ESP32 sketch (`esp32/esp32.ino`)
  - Continuous `WIFI_AP_STA` WiFi tethering with unique per-board SSID (`SmartDoor-XXXX`, captive portal at `http://192.168.4.1`) so WiFi can be changed anytime without multi-board collisions, even when old WiFi is dead
  - Owner-only WiFi verification code (`XXXX-XXXX`), generated on setup/claim, stored on both server and ESP32 NVS, automatically encrypting the paired SoftAP with WPA2-PSK (scannable via QR on Web/Android/iOS and cached offline on all clients)
  - Safe WiFi switch with 15s test & automatic rollback to prior working WiFi on failure, plus an optional backup/fallback WiFi slot
  - TLS Root CA pinning (`GTS Root R4`, `GlobalSign Root CA`, `ISRG Root X1`, `USERTrust RSA`) on `wss://`, NVS-persisted exponential lockout across reboots, owner tamper push alerts (`WIFI_CHANGED`, `WIFI_AUTH_FAILED`, `FACTORY_RESET`), and 3s physical `BOOT` button factory reset
  - Persistent WebSocket (`ws://` or `wss://`) client with heartbeat ping/pong, instant alarm state updates, and an offline event ring buffer

## Role Permissions

| Capability | Owner | Shared (`controller`) | Shared (`viewer`) |
| --- | :---: | :---: | :---: |
| View live device status & door logs | Yes | Yes | Yes |
| Receive push alerts (alarm, offline/online) | Yes | Yes | Yes |
| Toggle base alarm & quick disalarm overrides | Yes | Yes | No |
| View weekly schedule | Yes | Read-only | Read-only |
| Edit weekly schedule, rename, share, delete | Yes | No | No |
| View & rotate WiFi verification code | Yes | No | No |
| Leave shared device | No | Yes | Yes |

## Local Development

### 1. Rust Backend

```bash
cd backend
cp .env.example .env
# Fill in MONGODB_URI, MONGODB_DB, AUTH_SECRET, and optional VAPID / APNs / FCM settings
cargo run
```

By default the backend listens on `http://0.0.0.0:3001`.

### 2. Vite Frontend

```bash
cd frontend
npm install
npm run dev
```

Vite runs on `http://localhost:5173` and proxies `/api` and `/ws` to `http://127.0.0.1:3001`.

### 3. Android App (`android/`)

Requires JDK 17/21 (e.g. Android Studio's bundled JBR) and Android SDK 35:

```powershell
cd android
$env:JAVA_HOME = "C:\Program Files\Android\Android Studio\jbr"
.\gradlew.bat assembleDebug
# Output APK: android/app/build/outputs/apk/debug/app-debug.apk
```

Install onto a connected Android device with `adb install -r android/app/build/outputs/apk/debug/app-debug.apk`, or open `android/` in Android Studio. Default server URL is `https://smartdoor.annnekkk.com` (editable on the Login and Settings screens).

### 4. iOS App (`ios/`, built via `xtool` in WSL)

```bash
cd /mnt/c/Users/Annnekkk/Downloads/My-Dumb-Project/ios
# Build unsigned/debug .ipa:
xtool dev build --ipa
# Output IPA: ios/xtool/SmartDoor.ipa

# Build, sign, and run on a connected iPhone:
xtool dev run
```

> **Background APNs on iOS**: Live WebSocket notifications and Background App Refresh work out of the box on free Apple IDs. If you have a paid Apple Developer Program membership, uncomment `entitlementsPath: Resources/SmartDoor-APNs.entitlements` in `ios/xtool.yml` and set `APNS_KEY_ID`, `APNS_TEAM_ID`, `APNS_BUNDLE_ID`, and `APNS_PRIVATE_KEY_PATH` in `backend/.env`. You can also add `https://smartdoor.annnekkk.com` to your iPhone Home Screen in Safari to receive VAPID Web Push alerts while the app is closed.

### 5. ESP32 Firmware (`esp32/esp32.ino`)

Install these libraries in Arduino IDE (**Tools → Manage Libraries**):
- **ArduinoJson** by Benoit Blanchon (v7+)
- **WebSockets** by Markus Sattler (`Links2004/arduinoWebSockets`)

(`WiFi`, `WebServer`, `DNSServer`, `Preferences`, and `LiquidCrystal` are bundled with Arduino-ESP32 / Arduino IDE.)

Set `DEFAULT_SERVER_URL` in `esp32/esp32.ino` (e.g. `wss://smartdoor.annnekkk.com` or `ws://192.168.x.x:3001`) and flash to your ESP32.

## Production Deployment (Ubuntu + Caddy + systemd)

The server runs a single Rust binary serving the built Vite SPA (`FRONTEND_DIST`) alongside `/api/*`, `/ws/device`, and `/ws/user` on `127.0.0.1:3636`, reverse-proxied by Caddy at `https://smartdoor.annnekkk.com` and managed by `smartdoor.service` (`systemctl status smartdoor.service`).

## WebSocket Protocols

### ESP32 Device Socket (`/ws/device`)
- **Device → Server**: `claim`, `auth`, `event` (`DOOR_OPEN`, `DOOR_CLOSE`, `WIFI_CHANGED`, `WIFI_AUTH_FAILED`, `FACTORY_RESET`), `wifi_code_ack`, `ping`
- **Server → Device**: `claimed` (includes `wifiConfigCode`), `claim_error`, `state` (`alarmed`, optional `deviceName` / `wifiConfigCode`), `set_wifi_code`, `ack`, `pong`, `error`

### Mobile/User Push Socket (`/ws/user`)
- Authenticates via `Authorization: Bearer <jwt>`, `?token=<jwt>`, `smartdoor_session` cookie, or initial `{"type":"auth","token":"..."}` frame
- **Server → Client**: `connected`, `notification` (`id`, `kind`: `alarm|security|offline|online|test`, `title`, `body`, `deviceId`, `deviceName`, `time`), `pong`, `error`

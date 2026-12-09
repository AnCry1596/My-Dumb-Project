# SmartDoor

SmartDoor is an ESP32 door-alarm monitor with a Rust (`axum`) backend, a Vite + React frontend, MongoDB persistence, Web Push notifications, Owner/Shared device access control, and real-time ESP32 WebSocket communication.

## Architecture

- **`backend/`** — Rust (`axum`, `tokio`, `mongodb`, `web-push-native`)
  - Session auth via `HttpOnly` JWT cookie (`/api/auth/*`) compatible with existing `users` bcrypt hashes
  - Device management, recurring weekly schedules, temporary overrides, and **Owner / Shared** user roles (`viewer` & `controller`)
  - Real-time ESP32 WebSocket endpoint at `/ws/device` (pairing claim, token auth, live state push, door events, ping/pong heartbeat, and grace-period offline/back-online push alerts)
  - Optionally serves built Vite static files via `FRONTEND_DIST` for single-binary self-hosting behind Caddy
- **`frontend/`** — Vite + React 19 + TypeScript + Tailwind CSS v4 + React Router
  - Live door event logs across owned and shared devices (`/`)
  - Device management, pairing codes, alarm controls, weekly schedule editor, and per-device sharing panel (`/devices`)
  - Web Push notification subscription (`/sw.js`)
- **`esp32/`** — Arduino ESP32 sketch (`esp32/esp32.ino`)
  - WiFiManager captive portal (`SmartDoor-Setup`) for home WiFi + 6-digit pairing code
  - Persistent WebSocket (`ws://` or `wss://`) client with heartbeat ping/pong, instant alarm state updates, and an offline event ring buffer

## Role Permissions

| Capability | Owner | Shared (`controller`) | Shared (`viewer`) |
| --- | :---: | :---: | :---: |
| View live device status & door logs | Yes | Yes | Yes |
| Receive Web Push alerts (alarm, offline/online) | Yes | Yes | Yes |
| Toggle base alarm & quick disalarm overrides | Yes | Yes | No |
| View weekly schedule | Yes | Read-only | Read-only |
| Edit weekly schedule, rename, share, delete | Yes | No | No |
| Leave shared device | No | Yes | Yes |

## Local Development

### 1. Rust Backend

```bash
cd backend
cp .env.example .env
# Edit .env with your MONGODB_URI, MONGODB_DB, AUTH_SECRET, and optional VAPID keys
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

### 3. Production (Single Binary behind Caddy)

```bash
cd frontend && npm run build
cd ../backend && cargo build --release
```

Set `FRONTEND_DIST=../frontend/dist` and `PUBLIC_ORIGIN=https://smartdoor.annnekkk.com` in `backend/.env`, run `./target/release/smartdoor-backend`, and reverse-proxy the port in Caddy (Caddy proxies HTTP and WebSockets automatically).

### 4. ESP32 Firmware (`esp32/esp32.ino`)

Install these libraries in Arduino IDE (**Tools → Manage Libraries**):
- **WiFiManager** by tzapu
- **ArduinoJson** by Benoit Blanchon (v7+)
- **WebSockets** by Markus Sattler (`Links2004/arduinoWebSockets`)

Set `DEFAULT_SERVER_URL` in `esp32/esp32.ino` (e.g. `wss://smartdoor.annnekkk.com` or `ws://192.168.x.x:3001`) and flash to your ESP32.

## ESP32 WebSocket Protocol (`/ws/device`)

- **Device → Server**
  - Pair/Claim: `{"type":"claim","deviceId":"...","claimCode":"123456","token":"..."}`
  - Auth: `{"type":"auth","deviceId":"...","token":"..."}`
  - Event: `{"type":"event","event":"DOOR_OPEN","time":"2026-12-08T13:00:00Z"}`
  - Ping: `{"type":"ping"}`
- **Server → Device**
  - Claimed: `{"type":"claimed","name":"Front Door","alarmed":true,"serverTime":"..."}`
  - Claim error: `{"type":"claim_error","error":"..."}`
  - State push: `{"type":"state","alarmed":false,"serverTime":"..."}`
  - Event ack: `{"type":"ack","event":"DOOR_OPEN","alarm":true}`
  - Pong: `{"type":"pong","serverTime":"..."}`
  - Error: `{"type":"error","code":"unauthorized","error":"..."}`

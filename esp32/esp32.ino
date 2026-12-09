// SmartDoor ESP32 firmware — maintains a persistent WebSocket connection to the
// Rust SmartDoor backend for instant alarmed/disalarmed state updates, real-time
// online/offline presence, pairing claim, and door event logging.
//
// Libraries needed (Arduino IDE > Tools > Manage Libraries):
//   "WiFiManager" by tzapu
//   "ArduinoJson" by Benoit Blanchon (v7+)
//   "WebSockets" by Markus Sattler (Links2004/arduinoWebSockets)
//   "LiquidCrystal" is bundled with Arduino IDE, no install needed
//
// Wiring:
//   LOCK_LED_PIN -> LED (+ resistor) : stands in for the real lock actuator
//   HALL_PIN     -> A3144 D0, VCC->3V3, GND->GND (uses internal pull-up, LOW = magnet near = door closed)
//   BUZZER_PIN   -> active buzzer I/O pin, VCC->3V3, GND->GND
//   LCD1602 (parallel, 4-bit) -> RS->13, RW->GND, E->12, D4->14, D5->27, D6->26, D7->25
//                                 VSS->GND, VDD->5V, V0->contrast pot wiper, A->5V, K->GND
//
// Set USE_LCD to 0 to test without the LCD wired up — status prints to Serial (115200 baud) instead.
//
// First-boot setup: device starts its own WiFi AP "SmartDoor-Setup" (no password).
// Connect to it, a captive portal page opens automatically. Enter your home WiFi
// and the 6-digit pairing code shown on the dashboard's "Devices" page — that's
// it, only two things to fill in. The server URL comes from DEFAULT_SERVER_URL
// below (supports ws://, wss://, http://, or https:// — edit and reflash if you
// ever move servers).
// The device generates its own random auth token locally and registers it with
// the server over WebSocket on first connect using the pairing code. WiFiManager
// saves WiFi creds to flash; this sketch saves deviceId, deviceToken, and any
// pending pairing code to Preferences. To re-run setup later, hold BOOT (GPIO0)
// during power-on for 3s.
//
// Alarmed state is pushed from the server in real time over WebSocket whenever
// an owner/controller toggles it, sets a quick disalarm override, or a weekly
// schedule window starts/ends. Local buzzer control runs directly off HALL_PIN
// and the cached `alarmed` flag so it reacts instantly even if WiFi drops.

#define USE_LCD 1

#include <WiFi.h>
#include <WiFiManager.h>
#include <WebSocketsClient.h>
#include <Preferences.h>
#include <ArduinoJson.h>
#include <time.h>
#if USE_LCD
#include <LiquidCrystal.h>
#endif
#include <string.h>

const int LOCK_LED_PIN = 2;     // onboard LED stands in for real lock actuator
const int HALL_PIN     = 4;     // A3144 OUT, open-collector, LOW = magnet present = door closed
const int BUZZER_PIN   = 15;    // active buzzer, HIGH = on
const int SETUP_BUTTON_PIN = 0; // BOOT button on most ESP32 dev boards

const unsigned long WIFI_RETRY_MS = 5000;
const unsigned long SENSOR_DEBOUNCE_MS = 150;
const unsigned long LCD_CYCLE_MS = 4000;

// Local dev example: "ws://192.168.79.2:3001"
// Hosted example:    "wss://smartdoor.annnekkk.com" (also accepts https:// / http://)
const char* DEFAULT_SERVER_URL = "wss://smartdoor.annnekkk.com";

Preferences prefs;
WebSocketsClient webSocket;

String deviceId;         // stable per-chip id, generated once
String deviceToken;      // random secret this device generates itself, registered at claim time
String pendingClaimCode; // non-empty after captive portal until server confirms "claimed"

bool wsConnected = false;
bool wsAuthed = false;
bool alarmed = true;     // last known alarmed state pushed from server
bool lastDoorOpen = false;
bool rawDoorSample = false;
unsigned long lastDoorSampleChange = 0;
unsigned long lastWifiReconnect = 0;
unsigned long lastRow1Cycle = 0;
bool row1ShowingWifi = false; // row 0 alternates between door state and WiFi signal/IP

// Small ring buffer so door events triggered during a brief WiFi/WS reconnect aren't lost.
struct PendingEvent {
  String event;
  String time;
};
const int EVENT_QUEUE_CAP = 8;
PendingEvent eventQueue[EVENT_QUEUE_CAP];
int eventQueueHead = 0;
int eventQueueCount = 0;

#if USE_LCD
LiquidCrystal lcd(13, 12, 14, 27, 26, 25); // RS, E, D4, D5, D6, D7

// Custom 5x8 glyphs, slots 0-3 (LiquidCrystal supports up to 8). Drawn with lcd.write(n).
byte ICON_DOOR_OPEN[8]   = {0b01110, 0b10001, 0b10001, 0b10000, 0b10000, 0b10001, 0b01110, 0b00000};
byte ICON_DOOR_CLOSED[8] = {0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110, 0b00000};
byte ICON_BELL[8]        = {0b00100, 0b01110, 0b01110, 0b01110, 0b11111, 0b00000, 0b00100, 0b00000};
byte ICON_WIFI[8]        = {0b00000, 0b01110, 0b10001, 0b00100, 0b01010, 0b00000, 0b00100, 0b00000};
#endif

String stripTrailingSlash(String url) {
  while (url.endsWith("/")) url.remove(url.length() - 1);
  return url;
}

String generateToken() {
  String t;
  t.reserve(32);
  for (int i = 0; i < 32; i++) t += "0123456789abcdef"[esp_random() % 16];
  return t;
}

String isoTimestamp() {
  time_t now = time(nullptr);
  if (now < 100000) return ""; // NTP not synced yet — server will stamp its own UTC time
  struct tm t;
  gmtime_r(&now, &t);
  char buf[25];
  strftime(buf, sizeof(buf), "%Y-%m-%dT%H:%M:%SZ", &t);
  return String(buf);
}

// Parses ws://, wss://, http://, or https:// URLs into host, port, SSL flag, and /ws/device path.
void parseServerUrl(const String& rawUrl, bool& useSSL, String& host, uint16_t& port, String& path) {
  String url = stripTrailingSlash(rawUrl);
  useSSL = false;
  port = 80;

  if (url.startsWith("wss://")) {
    useSSL = true;
    port = 443;
    url.remove(0, 6);
  } else if (url.startsWith("https://")) {
    useSSL = true;
    port = 443;
    url.remove(0, 8);
  } else if (url.startsWith("ws://")) {
    url.remove(0, 5);
  } else if (url.startsWith("http://")) {
    url.remove(0, 7);
  }

  int slashIdx = url.indexOf('/');
  String hostPort = (slashIdx >= 0) ? url.substring(0, slashIdx) : url;
  String basePath = (slashIdx >= 0) ? stripTrailingSlash(url.substring(slashIdx)) : "";

  int colonIdx = hostPort.indexOf(':');
  if (colonIdx >= 0) {
    host = hostPort.substring(0, colonIdx);
    port = (uint16_t)hostPort.substring(colonIdx + 1).toInt();
  } else {
    host = hostPort;
  }

  path = basePath.endsWith("/ws/device") ? basePath : (basePath + "/ws/device");
}

void showLcdLine(int row, const char* text) {
#if USE_LCD
  lcd.setCursor(0, row);
  lcd.print(text);
  for (int i = strlen(text); i < 16; i++) lcd.print(' '); // pad to clear leftovers
#endif
}

void showLine2(const char* text) {
  Serial.println(text);
  showLcdLine(1, text);
}

void showAlarmRow(bool isAlarmed) {
  Serial.println(isAlarmed ? "Alarm: ON" : "Alarm: OFF");
#if USE_LCD
  lcd.setCursor(0, 1);
  lcd.write((uint8_t)2); // bell icon, slot 2
  String text = isAlarmed ? " Alarm: ON" : " Alarm: OFF";
  lcd.print(text);
  for (int i = text.length() + 1; i < 16; i++) lcd.print(' ');
#endif
}

void showDoorRow(bool isOpen) {
#if USE_LCD
  lcd.setCursor(0, 0);
  lcd.write((uint8_t)(isOpen ? 0 : 1));
  String text = isOpen ? " Door: OPEN" : " Door: CLOSED";
  lcd.print(text);
  for (int i = text.length() + 1; i < 16; i++) lcd.print(' ');
#endif
}

void showWifiRow(int row) {
#if USE_LCD
  lcd.setCursor(0, row);
  lcd.write((uint8_t)3); // wifi icon, slot 3
  String line = String(WiFi.RSSI()) + "dBm " + WiFi.localIP().toString();
  if (line.length() > 15) line = line.substring(0, 15);
  lcd.print(line);
  for (int i = line.length(); i < 15; i++) lcd.print(' ');
#endif
}

// Blocking scroll, only used in the setup portal (nothing else is competing for the LCD then).
void scrollLine(int row, const String& text, int cycles, int stepDelayMs) {
#if USE_LCD
  String padded = text + "   ";
  int len = padded.length();
  for (int c = 0; c < cycles; c++) {
    for (int i = 0; i < len; i++) {
      String window;
      for (int k = 0; k < 16; k++) window += padded[(i + k) % len];
      lcd.setCursor(0, row);
      lcd.print(window);
      delay(stepDelayMs);
    }
  }
#endif
}

// ---- WebSocket messaging ----

void sendWsJson(const JsonDocument& doc) {
  String out;
  serializeJson(doc, out);
  webSocket.sendTXT(out);
}

void sendClaimMessage() {
  JsonDocument doc;
  doc["type"] = "claim";
  doc["deviceId"] = deviceId;
  doc["claimCode"] = pendingClaimCode;
  doc["token"] = deviceToken;
  Serial.println("[WS] Sending pairing claim...");
  sendWsJson(doc);
}

void sendAuthMessage() {
  JsonDocument doc;
  doc["type"] = "auth";
  doc["deviceId"] = deviceId;
  doc["token"] = deviceToken;
  Serial.println("[WS] Sending auth...");
  sendWsJson(doc);
}

void sendEventNow(const String& eventName, const String& timestamp) {
  JsonDocument doc;
  doc["type"] = "event";
  doc["event"] = eventName;
  if (!timestamp.isEmpty()) {
    doc["time"] = timestamp;
  }
  Serial.println("[WS] Sending event: " + eventName);
  sendWsJson(doc);
}

void enqueueEvent(const char* eventName) {
  String ts = isoTimestamp();
  if (wsAuthed && wsConnected) {
    sendEventNow(String(eventName), ts);
    return;
  }

  // Buffer event until WebSocket reconnects and authenticates
  if (eventQueueCount == EVENT_QUEUE_CAP) {
    eventQueueHead = (eventQueueHead + 1) % EVENT_QUEUE_CAP;
    eventQueueCount--;
  }
  int tail = (eventQueueHead + eventQueueCount) % EVENT_QUEUE_CAP;
  eventQueue[tail].event = eventName;
  eventQueue[tail].time = ts;
  eventQueueCount++;
  Serial.println("[WS] Queued offline event: " + String(eventName));
}

void flushPendingEvents() {
  while (wsAuthed && wsConnected && eventQueueCount > 0) {
    PendingEvent& item = eventQueue[eventQueueHead];
    sendEventNow(item.event, item.time);
    eventQueueHead = (eventQueueHead + 1) % EVENT_QUEUE_CAP;
    eventQueueCount--;
  }
}

void onWebSocketEvent(WStype_t type, uint8_t* payload, size_t length) {
  switch (type) {
    case WStype_DISCONNECTED:
      if (wsConnected) {
        Serial.println("[WS] Disconnected — will auto-reconnect");
      }
      wsConnected = false;
      wsAuthed = false;
      break;

    case WStype_CONNECTED:
      Serial.printf("[WS] Connected to %s\n", payload ? (const char*)payload : "");
      wsConnected = true;
      wsAuthed = false;
      if (!pendingClaimCode.isEmpty()) {
        sendClaimMessage();
      } else {
        sendAuthMessage();
      }
      break;

    case WStype_TEXT: {
      JsonDocument doc;
      DeserializationError err = deserializeJson(doc, payload, length);
      if (err) {
        Serial.println("[WS] Failed to parse JSON: " + String(err.c_str()));
        return;
      }

      const char* msgType = doc["type"] | "";
      if (strcmp(msgType, "claimed") == 0) {
        Serial.println("[WS] Pairing claimed! Device name: " + String(doc["name"] | ""));
        pendingClaimCode = "";
        prefs.remove("pendingClaim");
        wsAuthed = true;
        alarmed = doc["alarmed"] | true;
        showAlarmRow(alarmed);
        flushPendingEvents();
      } else if (strcmp(msgType, "claim_error") == 0) {
        Serial.println("[WS] Pairing claim rejected: " + String(doc["error"] | "unknown"));
        pendingClaimCode = "";
        prefs.remove("pendingClaim");
        showLine2("Claim failed");
      } else if (strcmp(msgType, "state") == 0) {
        wsAuthed = true;
        alarmed = doc["alarmed"] | true;
        showAlarmRow(alarmed);
        flushPendingEvents();
      } else if (strcmp(msgType, "ack") == 0) {
        Serial.printf(
          "[WS] Event ack: %s (alarm=%s)\n",
          doc["event"] | "",
          (doc["alarm"] | false) ? "true" : "false"
        );
      } else if (strcmp(msgType, "error") == 0) {
        const char* code = doc["code"] | "";
        const char* msg = doc["error"] | "";
        Serial.printf("[WS] Server error [%s]: %s\n", code, msg);
        if (strcmp(code, "unauthorized") == 0) {
          wsAuthed = false;
          showLine2("Unpaired device");
        }
      }
      break;
    }

    case WStype_ERROR:
      Serial.println("[WS] Transport error");
      break;

    case WStype_PING:
    case WStype_PONG:
    case WStype_BIN:
    case WStype_FRAGMENT_TEXT_START:
    case WStype_FRAGMENT_BIN_START:
    case WStype_FRAGMENT:
    case WStype_FRAGMENT_FIN:
      break;
  }
}

void startWebSocketClient() {
  bool useSSL = false;
  String host;
  uint16_t port = 80;
  String path;
  parseServerUrl(DEFAULT_SERVER_URL, useSSL, host, port, path);

  Serial.printf(
    "[WS] Connecting to %s://%s:%u%s\n",
    useSSL ? "wss" : "ws",
    host.c_str(),
    port,
    path.c_str()
  );

  webSocket.onEvent(onWebSocketEvent);
  webSocket.setReconnectInterval(3000);
  // Active ping/pong heartbeat detects half-open TCP drops quickly on ESP32 TLS sockets.
  webSocket.enableHeartbeat(15000, 5000, 2);

  if (useSSL) {
    // Empty fingerprint skips CA pinning (like WiFiClientSecure::setInsecure()),
    // and empty protocol omits the default "arduino" Sec-WebSocket-Protocol header.
    webSocket.beginSSL(host.c_str(), port, path.c_str(), "", "");
  } else {
    webSocket.begin(host.c_str(), port, path.c_str(), "");
  }
}

void publishStatus(bool isOpen) {
  Serial.println(isOpen ? "Door: OPEN" : "Door: CLOSED");
  if (!row1ShowingWifi) showDoorRow(isOpen);
  enqueueEvent(isOpen ? "DOOR_OPEN" : "DOOR_CLOSE");
}

void syncNtpTime() {
  configTime(0, 0, "pool.ntp.org");
  Serial.print("Syncing time");
  unsigned long start = millis();
  while (time(nullptr) < 100000 && millis() - start < 10000) {
    delay(250);
    Serial.print(".");
  }
  Serial.println(time(nullptr) >= 100000 ? " done" : " timeout (will use server clock)");
}

// Runs the WiFiManager captive portal: device becomes its own WiFi AP ("SmartDoor-Setup"),
// serves a config page with a pairing-code field alongside WiFiManager's own WiFi
// SSID/password fields.
void runSetupPortal() {
  WiFiManager wm;

  wm.setTitle("SmartDoor Setup");
  wm.setCustomHeadElement(
    "<style>body{text-align:center}</style>"
    "<p>Connect this device to your home WiFi, then enter the 6-digit pairing "
    "code shown on the SmartDoor dashboard's \"Devices\" page.</p>"
  );

  WiFiManagerParameter p_claim("claim", "Pairing Code (from dashboard)", "", 8);
  wm.addParameter(&p_claim);

  wm.setConfigPortalTimeout(300); // 5 min, then reboot and retry rather than hang forever

  Serial.println("Starting setup portal: connect to WiFi \"SmartDoor-Setup\"");
#if USE_LCD
  lcd.clear();
  lcd.setCursor(0, 0);
  lcd.print("Setup wifi:");
  scrollLine(1, "Join SmartDoor-Setup, no password", 2, 300);
  lcd.setCursor(0, 1);
  lcd.print("SmartDoor-Setup");
#endif

  if (!wm.autoConnect("SmartDoor-Setup")) {
    Serial.println("Setup portal timed out, rebooting...");
    delay(1000);
    ESP.restart();
  }

  String enteredCode = String(p_claim.getValue());
  enteredCode.trim();
  if (!enteredCode.isEmpty()) {
    pendingClaimCode = enteredCode;
    prefs.putString("pendingClaim", pendingClaimCode);
  }

  Serial.println("WiFi connected, IP=" + WiFi.localIP().toString());
  syncNtpTime();
}

// Holding BOOT (GPIO0) for 3s at power-on forces the setup portal even if WiFi
// creds are already saved — the normal way to re-pair or move to a new WiFi network.
bool setupButtonHeld() {
  pinMode(SETUP_BUTTON_PIN, INPUT_PULLUP);
  if (digitalRead(SETUP_BUTTON_PIN) != LOW) return false;
  unsigned long start = millis();
  while (digitalRead(SETUP_BUTTON_PIN) == LOW) {
    if (millis() - start > 3000) return true;
  }
  return false;
}

void setup() {
  Serial.begin(115200);

  pinMode(LOCK_LED_PIN, OUTPUT);
  pinMode(HALL_PIN, INPUT_PULLUP);
  pinMode(BUZZER_PIN, OUTPUT);

#if USE_LCD
  lcd.begin(16, 2);
  lcd.createChar(0, ICON_DOOR_OPEN);
  lcd.createChar(1, ICON_DOOR_CLOSED);
  lcd.createChar(2, ICON_BELL);
  lcd.createChar(3, ICON_WIFI);
  lcd.setCursor(0, 0);
  lcd.print("Starting...");
#endif

  prefs.begin("smartdoor", false);
  deviceId = prefs.getString("deviceId", "");
  if (deviceId.isEmpty()) {
    deviceId = "esp32-" + String((uint32_t)ESP.getEfuseMac(), HEX);
    prefs.putString("deviceId", deviceId);
  }
  deviceToken = prefs.getString("deviceToken", "");
  if (deviceToken.isEmpty()) {
    deviceToken = generateToken();
    prefs.putString("deviceToken", deviceToken);
  }
  pendingClaimCode = prefs.getString("pendingClaim", "");

  bool forceSetup = setupButtonHeld();

  if (forceSetup) {
    runSetupPortal();
  } else {
    WiFi.mode(WIFI_STA);
    WiFi.begin(); // uses credentials WiFiManager already saved to flash
    Serial.print("Connecting to saved WiFi");
    unsigned long start = millis();
    while (WiFi.status() != WL_CONNECTED) {
      delay(500);
      Serial.print(".");
      if (millis() - start > 15000) {
        Serial.println(" failed, falling back to setup portal");
        runSetupPortal();
        break;
      }
    }
    if (WiFi.status() == WL_CONNECTED) {
      Serial.println(" connected, IP=" + WiFi.localIP().toString());
      syncNtpTime();
    }
  }

  lastDoorOpen = digitalRead(HALL_PIN) == HIGH;
  rawDoorSample = lastDoorOpen;
  showDoorRow(lastDoorOpen);
  showLine2("Connecting WS...");

  startWebSocketClient();
}

void loop() {
  // Keep WebSocket responsive whenever WiFi is connected; retry WiFi non-blockingly if dropped.
  if (WiFi.status() != WL_CONNECTED) {
    if (millis() - lastWifiReconnect > WIFI_RETRY_MS) {
      lastWifiReconnect = millis();
      Serial.println("WiFi dropped, reconnecting...");
      WiFi.reconnect();
    }
  } else {
    webSocket.loop();
  }

#if USE_LCD
  // Row 0 alternates between door state and WiFi signal/IP every 4s; row 1 (alarm) is untouched.
  if (millis() - lastRow1Cycle > LCD_CYCLE_MS) {
    lastRow1Cycle = millis();
    row1ShowingWifi = !row1ShowingWifi;
    if (row1ShowingWifi) showWifiRow(0);
    else showDoorRow(lastDoorOpen);
  }
#endif

  bool sample = digitalRead(HALL_PIN) == HIGH; // no magnet nearby = door open

  // Drive the buzzer off the sensor immediately — before any network work — so it
  // reacts instantly even if the server or WiFi is unreachable.
  digitalWrite(BUZZER_PIN, (sample && alarmed) ? HIGH : LOW);

  if (sample != rawDoorSample) {
    rawDoorSample = sample;
    lastDoorSampleChange = millis();
  }

  if (sample != lastDoorOpen && (millis() - lastDoorSampleChange >= SENSOR_DEBOUNCE_MS)) {
    lastDoorOpen = sample;
    publishStatus(lastDoorOpen);
  }

  delay(10); // short yield so webSocket.loop() stays fast without starving idle task
}

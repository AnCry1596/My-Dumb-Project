// SmartDoor ESP32 firmware — maintains a persistent TLS-verified WebSocket
// connection to the Rust SmartDoor backend for instant alarmed/disalarmed state
// updates, real-time online/offline presence, pairing claim, door/security event
// logging, and continuous WPA2-secured WiFi tethering (WIFI_AP_STA).
//
// Libraries needed (Arduino IDE > Tools > Manage Libraries):
//   "ArduinoJson" by Benoit Blanchon (v7+)
//   "WebSockets" by Markus Sattler (Links2004/arduinoWebSockets)
//   Built-in ESP32 / Arduino libraries (no install needed):
//     WiFi, WebServer, DNSServer, Preferences, LiquidCrystal
//
// Wiring:
//   LOCK_LED_PIN -> LED (+ resistor) : stands in for the real lock actuator
//   HALL_PIN     -> A3144 D0, VCC->3V3, GND->GND (uses internal pull-up, LOW = magnet near = door closed)
//   BUZZER_PIN   -> active buzzer I/O pin, VCC->3V3, GND->GND
//   LCD1602 (parallel, 4-bit) -> RS->13, RW->GND, E->12, D4->14, D5->27, D6->26, D7->25
//                                 VSS->GND, VDD->5V, V0->contrast pot wiper, A->5V, K->GND
//
// Set USE_LCD to 0 to test without the LCD wired up — status prints to Serial (115200 baud) instead.
// Set VERIFY_TLS_CA to 0 only if testing locally against a self-signed wss:// certificate.
//
// Continuous WiFi Tethering, Security & Recovery:
//   - Unique per-board SoftAP SSID: "SmartDoor-XXXX" (last 4 hex chars of deviceId),
//     running continuously in WIFI_AP_STA mode with captive portal at http://192.168.4.1.
//   - Initial setup (unpaired): SoftAP starts OPEN so you can join, enter home WiFi +
//     6-digit pairing code from the dashboard's "Devices" page.
//   - Once paired ("claimed", or on next "auth" for upgraded devices), the server issues
//     an 8-char WiFi Verification Code (XXXX-XXXX). Both server (owner page only) and
//     ESP32 NVS persist it, and the SoftAP immediately switches to WPA2-PSK using that
//     code as its WiFi password (scannable via QR on the owner page).
//   - Changing WiFi (or setting a backup WiFi / re-pairing) works completely offline when
//     the old WiFi is dead: verified against NVS in constant time with NVS-persisted
//     exponential lockout (5 bad tries -> 60s/120s/240s/480s/900s, survives power cycle).
//   - Safe WiFi rollback: newly submitted primary credentials are tested for 15s before
//     committing to NVS; on failure, the previous working WiFi is kept automatically.
//   - Backup WiFi failover: optional secondary SSID/password automatically takes over
//     if the primary network stays unreachable.
//   - Tamper & audit alerts: WIFI_CHANGED, WIFI_AUTH_FAILED, and FACTORY_RESET events
//     are queued and pushed to the owner.
//   - Physical escape hatch: hold BOOT (GPIO0) for 3 seconds (at boot or while running)
//     to factory-reset WiFi credentials, backup WiFi, lockout state, and verification code.

#define USE_LCD       1
#define VERIFY_TLS_CA 1

#include <WiFi.h>
#include <WebServer.h>
#include <DNSServer.h>
#include <WebSocketsClient.h>
#include <Preferences.h>
#include <ArduinoJson.h>
#include <esp_wifi.h>
#include <time.h>
#if USE_LCD
#include <LiquidCrystal.h>
#endif
#include <string.h>

// ---- Hardware pins & timing constants ----
const int LOCK_LED_PIN     = 2;  // onboard LED stands in for real lock actuator
const int HALL_PIN         = 4;  // A3144 OUT, open-collector, LOW = magnet present = door closed
const int BUZZER_PIN       = 15; // active buzzer, HIGH = on
const int SETUP_BUTTON_PIN = 0;  // BOOT button on most ESP32 dev boards

const unsigned long SENSOR_DEBOUNCE_MS       = 150;
const unsigned long LCD_CYCLE_MS             = 4000;
const unsigned long WIFI_CONNECT_TIMEOUT_MS  = 15000;
const unsigned long WIFI_RETRY_INTERVAL_MS   = 15000;
const unsigned long PORTAL_IDLE_BEFORE_RETRY = 15000;
const unsigned long BOOT_RESET_HOLD_MS       = 3000;
const int           MAX_AUTH_FAILURES        = 5;
const uint32_t      BASE_AUTH_LOCKOUT_SECS   = 60;
const uint32_t      MAX_AUTH_LOCKOUT_SECS    = 900;
const int           PRIMARY_FAILOVER_CYCLES  = 3;
const int           MAX_SCAN_RESULTS         = 16;

// Continuous SoftAP network config
const IPAddress AP_IP(192, 168, 4, 1);
const IPAddress AP_NETMASK(255, 255, 255, 0);
const byte DNS_PORT = 53;

// Local dev example: "ws://192.168.79.2:3001"
// Hosted example:    "wss://smartdoor.annnekkk.com" (also accepts https:// / http://)
const char* DEFAULT_SERVER_URL = "wss://smartdoor.annnekkk.com";

#if VERIFY_TLS_CA
// Pinned Root CA bundle for wss:// verification:
//   1. GTS Root R4 (Google Trust Services, valid to 2036-06-22 — Cloudflare/smartdoor.annnekkk.com)
//   2. GlobalSign Root CA (cross-sign for GTS Root R4, valid to 2028-01-28)
//   3. ISRG Root X1 (Let's Encrypt, valid to 2035-06-04)
//   4. USERTrust RSA Certification Authority (ZeroSSL / Sectigo, valid to 2038-01-18)
static const char ROOT_CA_BUNDLE[] PROGMEM =
"-----BEGIN CERTIFICATE-----\n"
"MIICCTCCAY6gAwIBAgINAgPlwGjvYxqccpBQUjAKBggqhkjOPQQDAzBHMQswCQYD\n"
"VQQGEwJVUzEiMCAGA1UEChMZR29vZ2xlIFRydXN0IFNlcnZpY2VzIExMQzEUMBIG\n"
"A1UEAxMLR1RTIFJvb3QgUjQwHhcNMTYwNjIyMDAwMDAwWhcNMzYwNjIyMDAwMDAw\n"
"WjBHMQswCQYDVQQGEwJVUzEiMCAGA1UEChMZR29vZ2xlIFRydXN0IFNlcnZpY2Vz\n"
"IExMQzEUMBIGA1UEAxMLR1RTIFJvb3QgUjQwdjAQBgcqhkjOPQIBBgUrgQQAIgNi\n"
"AATzdHOnaItgrkO4NcWBMHtLSZ37wWHO5t5GvWvVYRg1rkDdc/eJkTBa6zzuhXyi\n"
"QHY7qca4R9gq55KRanPpsXI5nymfopjTX15YhmUPoYRlBtHci8nHc8iMai/lxKvR\n"
"HYqjQjBAMA4GA1UdDwEB/wQEAwIBhjAPBgNVHRMBAf8EBTADAQH/MB0GA1UdDgQW\n"
"BBSATNbrdP9JNqPV2Py1PsVq8JQdjDAKBggqhkjOPQQDAwNpADBmAjEA6ED/g94D\n"
"9J+uHXqnLrmvT/aDHQ4thQEd0dlq7A/Cr8deVl5c1RxYIigL9zC2L7F8AjEA8GE8\n"
"p/SgguMh1YQdc4acLa/KNJvxn7kjNuK8YAOdgLOaVsjh4rsUecrNIdSUtUlD\n"
"-----END CERTIFICATE-----\n"
"-----BEGIN CERTIFICATE-----\n"
"MIIDdTCCAl2gAwIBAgILBAAAAAABFUtaw5QwDQYJKoZIhvcNAQEFBQAwVzELMAkG\n"
"A1UEBhMCQkUxGTAXBgNVBAoTEEdsb2JhbFNpZ24gbnYtc2ExEDAOBgNVBAsTB1Jv\n"
"b3QgQ0ExGzAZBgNVBAMTEkdsb2JhbFNpZ24gUm9vdCBDQTAeFw05ODA5MDExMjAw\n"
"MDBaFw0yODAxMjgxMjAwMDBaMFcxCzAJBgNVBAYTAkJFMRkwFwYDVQQKExBHbG9i\n"
"YWxTaWduIG52LXNhMRAwDgYDVQQLEwdSb290IENBMRswGQYDVQQDExJHbG9iYWxT\n"
"aWduIFJvb3QgQ0EwggEiMA0GCSqGSIb3DQEBAQUAA4IBDwAwggEKAoIBAQDaDuaZ\n"
"jc6j40+Kfvvxi4Mla+pIH/EqsLmVEQS98GPR4mdmzxzdzxtIK+6NiY6arymAZavp\n"
"xy0Sy6scTHAHoT0KMM0VjU/43dSMUBUc71DuxC73/OlS8pF94G3VNTCOXkNz8kHp\n"
"1Wrjsok6Vjk4bwY8iGlbKk3Fp1S4bInMm/k8yuX9ifUSPJJ4ltbcdG6TRGHRjcdG\n"
"snUOhugZitVtbNV4FpWi6cgKOOvyJBNPc1STE4U6G7weNLWLBYy5d4ux2x8gkasJ\n"
"U26Qzns3dLlwR5EiUWMWea6xrkEmCMgZK9FGqkjWZCrXgzT/LCrBbBlDSgeF59N8\n"
"9iFo7+ryUp9/k5DPAgMBAAGjQjBAMA4GA1UdDwEB/wQEAwIBBjAPBgNVHRMBAf8E\n"
"BTADAQH/MB0GA1UdDgQWBBRge2YaRQ2XyolQL30EzTSo//z9SzANBgkqhkiG9w0B\n"
"AQUFAAOCAQEA1nPnfE920I2/7LqivjTFKDK1fPxsnCwrvQmeU79rXqoRSLblCKOz\n"
"yj1hTdNGCbM+w6DjY1Ub8rrvrTnhQ7k4o+YviiY776BQVvnGCv04zcQLcFGUl5gE\n"
"38NflNUVyRRBnMRddWQVDf9VMOyGj/8N7yy5Y0b2qvzfvGn9LhJIZJrglfCm7ymP\n"
"AbEVtQwdpf5pLGkkeB6zpxxxYu7KyJesF12KwvhHhm4qxFYxldBniYUr+WymXUad\n"
"DKqC5JlR3XC321Y9YeRq4VzW9v493kHMB65jUr9TU/Qr6cf9tveCX4XSQRjbgbME\n"
"HMUfpIBvFSDJ3gyICh3WZlXi/EjJKSZp4A==\n"
"-----END CERTIFICATE-----\n"
"-----BEGIN CERTIFICATE-----\n"
"MIIFazCCA1OgAwIBAgIRAIIQz7DSQONZRGPgu2OCiwAwDQYJKoZIhvcNAQELBQAw\n"
"TzELMAkGA1UEBhMCVVMxKTAnBgNVBAoTIEludGVybmV0IFNlY3VyaXR5IFJlc2Vh\n"
"cmNoIEdyb3VwMRUwEwYDVQQDEwxJU1JHIFJvb3QgWDEwHhcNMTUwNjA0MTEwNDM4\n"
"WhcNMzUwNjA0MTEwNDM4WjBPMQswCQYDVQQGEwJVUzEpMCcGA1UEChMgSW50ZXJu\n"
"ZXQgU2VjdXJpdHkgUmVzZWFyY2ggR3JvdXAxFTATBgNVBAMTDElTUkcgUm9vdCBY\n"
"MTCCAiIwDQYJKoZIhvcNAQEBBQADggIPADCCAgoCggIBAK3oJHP0FDfzm54rVygc\n"
"h77ct984kIxuPOZXoHj3dcKi/vVqbvYATyjb3miGbESTtrFj/RQSa78f0uoxmyF+\n"
"0TM8ukj13Xnfs7j/EvEhmkvBioZxaUpmZmyPfjxwv60pIgbz5MDmgK7iS4+3mX6U\n"
"A5/TR5d8mUgjU+g4rk8Kb4Mu0UlXjIB0ttov0DiNewNwIRt18jA8+o+u3dpjq+sW\n"
"T8KOEUt+zwvo/7V3LvSye0rgTBIlDHCNAymg4VMk7BPZ7hm/ELNKjD+Jo2FR3qyH\n"
"B5T0Y3HsLuJvW5iB4YlcNHlsdu87kGJ55tukmi8mxdAQ4Q7e2RCOFvu396j3x+UC\n"
"B5iPNgiV5+I3lg02dZ77DnKxHZu8A/lJBdiB3QW0KtZB6awBdpUKD9jf1b0SHzUv\n"
"KBds0pjBqAlkd25HN7rOrFleaJ1/ctaJxQZBKT5ZPt0m9STJEadao0xAH0ahmbWn\n"
"OlFuhjuefXKnEgV4We0+UXgVCwOPjdAvBbI+e0ocS3MFEvzG6uBQE3xDk3SzynTn\n"
"jh8BCNAw1FtxNrQHusEwMFxIt4I7mKZ9YIqioymCzLq9gwQbooMDQaHWBfEbwrbw\n"
"qHyGO0aoSCqI3Haadr8faqU9GY/rOPNk3sgrDQoo//fb4hVC1CLQJ13hef4Y53CI\n"
"rU7m2Ys6xt0nUW7/vGT1M0NPAgMBAAGjQjBAMA4GA1UdDwEB/wQEAwIBBjAPBgNV\n"
"HRMBAf8EBTADAQH/MB0GA1UdDgQWBBR5tFnme7bl5AFzgAiIyBpY9umbbjANBgkq\n"
"hkiG9w0BAQsFAAOCAgEAVR9YqbyyqFDQDLHYGmkgJykIrGF1XIpu+ILlaS/V9lZL\n"
"ubhzEFnTIZd+50xx+7LSYK05qAvqFyFWhfFQDlnrzuBZ6brJFe+GnY+EgPbk6ZGQ\n"
"3BebYhtF8GaV0nxvwuo77x/Py9auJ/GpsMiu/X1+mvoiBOv/2X/qkSsisRcOj/KK\n"
"NFtY2PwByVS5uCbMiogziUwthDyC3+6WVwW6LLv3xLfHTjuCvjHIInNzktHCgKQ5\n"
"ORAzI4JMPJ+GslWYHb4phowim57iaztXOoJwTdwJx4nLCgdNbOhdjsnvzqvHu7Ur\n"
"TkXWStAmzOVyyghqpZXjFaH3pO3JLF+l+/+sKAIuvtd7u+Nxe5AW0wdeRlN8NwdC\n"
"jNPElpzVmbUq4JUagEiuTDkHzsxHpFKVK7q4+63SM1N95R1NbdWhscdCb+ZAJzVc\n"
"oyi3B43njTOQ5yOf+1CceWxG1bQVs5ZufpsMljq4Ui0/1lvh+wjChP4kqKOJ2qxq\n"
"4RgqsahDYVvTH9w7jXbyLeiNdd8XM2w9U/t7y0Ff/9yi0GE44Za4rF2LN9d11TPA\n"
"mRGunUHBcnWEvgJBQl9nJEiU0Zsnvgc/ubhPgXRR4Xq37Z0j4r7g1SgEEzwxA57d\n"
"emyPxgcYxn/eR44/KJ4EBs+lVDR3veyJm+kXQ99b21/+jh5Xos1AnX5iItreGCc=\n"
"-----END CERTIFICATE-----\n"
"-----BEGIN CERTIFICATE-----\n"
"MIIF3jCCA8agAwIBAgIQAf1tMPyjylGoG7xkDjUDLTANBgkqhkiG9w0BAQwFADCB\n"
"iDELMAkGA1UEBhMCVVMxEzARBgNVBAgTCk5ldyBKZXJzZXkxFDASBgNVBAcTC0pl\n"
"cnNleSBDaXR5MR4wHAYDVQQKExVUaGUgVVNFUlRSVVNUIE5ldHdvcmsxLjAsBgNV\n"
"BAMTJVVTRVJUcnVzdCBSU0EgQ2VydGlmaWNhdGlvbiBBdXRob3JpdHkwHhcNMTAw\n"
"MjAxMDAwMDAwWhcNMzgwMTE4MjM1OTU5WjCBiDELMAkGA1UEBhMCVVMxEzARBgNV\n"
"BAgTCk5ldyBKZXJzZXkxFDASBgNVBAcTC0plcnNleSBDaXR5MR4wHAYDVQQKExVU\n"
"aGUgVVNFUlRSVVNUIE5ldHdvcmsxLjAsBgNVBAMTJVVTRVJUcnVzdCBSU0EgQ2Vy\n"
"dGlmaWNhdGlvbiBBdXRob3JpdHkwggIiMA0GCSqGSIb3DQEBAQUAA4ICDwAwggIK\n"
"AoICAQCAEmUXNg7D2wiz0KxXDXbtzSfTTK1Qg2HiqiBNCS1kCdzOiZ/MPans9s/B\n"
"3PHTsdZ7NygRK0faOca8Ohm0X6a9fZ2jY0K2dvKpOyuR+OJv0OwWIJAJPuLodMkY\n"
"tJHUYmTbf6MG8YgYapAiPLz+E/CHFHv25B+O1ORRxhFnRghRy4YUVD+8M/5+bJz/\n"
"Fp0YvVGONaanZshyZ9shZrHUm3gDwFA66Mzw3LyeTP6vBZY1H1dat//O+T23LLb2\n"
"VN3I5xI6Ta5MirdcmrS3ID3KfyI0rn47aGYBROcBTkZTmzNg95S+UzeQc0PzMsNT\n"
"79uq/nROacdrjGCT3sTHDN/hMq7MkztReJVni+49Vv4M0GkPGw/zJSZrM233bkf6\n"
"c0Plfg6lZrEpfDKEY1WJxA3Bk1QwGROs0303p+tdOmw1XNtB1xLaqUkL39iAigmT\n"
"Yo61Zs8liM2EuLE/pDkP2QKe6xJMlXzzawWpXhaDzLhn4ugTncxbgtNMs+1b/97l\n"
"c6wjOy0AvzVVdAlJ2ElYGn+SNuZRkg7zJn0cTRe8yexDJtC/QV9AqURE9JnnV4ee\n"
"UB9XVKg+/XRjL7FQZQnmWEIuQxpMtPAlR1n6BB6T1CZGSlCBst6+eLf8ZxXhyVeE\n"
"Hg9j1uliutZfVS7qXMYoCAQlObgOK6nyTJccBz8NUvXt7y+CDwIDAQABo0IwQDAd\n"
"BgNVHQ4EFgQUU3m/WqorSs9UgOHYm8Cd8rIDZsswDgYDVR0PAQH/BAQDAgEGMA8G\n"
"A1UdEwEB/wQFMAMBAf8wDQYJKoZIhvcNAQEMBQADggIBAFzUfA3P9wF9QZllDHPF\n"
"Up/L+M+ZBn8b2kMVn54CVVeWFPFSPCeHlCjtHzoBN6J2/FNQwISbxmtOuowhT6KO\n"
"VWKR82kV2LyI48SqC/3vqOlLVSoGIG1VeCkZ7l8wXEskEVX/JJpuXior7gtNn3/3\n"
"ATiUFJVDBwn7YKnuHKsSjKCaXqeYalltiz8I+8jRRa8YFWSQEg9zKC7F4iRO/Fjs\n"
"8PRF/iKz6y+O0tlFYQXBl2+odnKPi4w2r78NBc5xjeambx9spnFixdjQg3IM8WcR\n"
"iQycE0xyNN+81XHfqnHd4blsjDwSXWXavVcStkNr/+XeTWYRUc+ZruwXtuhxkYze\n"
"Sf7dNXGiFSeUHM9h4ya7b6NnJSFd5t0dCy5oGzuCr+yDZ4XUmFF0sbmZgIn/f3gZ\n"
"XHlKYC6SQK5MNyosycdiyA5d9zZbyuAlJQG03RoHnHcAP9Dc1ew91Pq7P8yF1m9/\n"
"qS3fuQL39ZeatTXaw2ewh0qpKJ4jjv9cJ2vhsE/zB+4ALtRZh8tSQZXq9EfX7mRB\n"
"VXyNWQKV3WKdwrnuWih0hKWbt5DHDAff9Yk2dDLWKMGwsAvgnEzDHNb842m1R0aB\n"
"L6KCq9NjRHDEjf8tM7qtj3u1cIiuPhnPQCjY/MiQu12ZIvVS5ljFH4gxQ+6IHdfG\n"
"jjxDah2nGN59PRbxYvnKkKj9\n"
"-----END CERTIFICATE-----\n";
#endif

Preferences prefs;
WebSocketsClient webSocket;
DNSServer dnsServer;
WebServer portalServer(80);

// ---- Persistent device & WiFi state ----
String deviceId;         // stable per-chip id, generated once ("esp32-xxxxxxxx")
String apSsid;           // unique per-board SoftAP SSID ("SmartDoor-XXXX")
String deviceToken;      // random secret this device generates itself, registered at claim time
String deviceName;       // friendly name synced from server
String pendingClaimCode; // non-empty until server confirms "claimed"
String wifiConfigCode;   // normalized uppercase verification code (no hyphen), synced with server
String savedSsid;        // committed working primary STA WiFi SSID
String savedPass;        // committed working primary STA WiFi password
String backupSsid;       // optional fallback/backup STA WiFi SSID
String backupPass;       // optional fallback/backup STA WiFi password

// ---- Runtime connectivity, safe rollback & portal state ----
bool wsConnected = false;
bool wsAuthed = false;
bool alarmed = true;     // last known alarmed state pushed from server
bool lastDoorOpen = false;
bool rawDoorSample = false;
unsigned long lastDoorSampleChange = 0;
unsigned long lastRow1Cycle = 0;
bool row1ShowingWifi = false;

bool wasWifiConnected = false;
bool staConnecting = false;
unsigned long staAttemptStartedAt = 0;
unsigned long lastWifiAttemptAt = 0;
bool portalActiveRecently = false;
unsigned long lastPortalActivityAt = 0;

// Deferred actions so HTTP/WS frames flush before radio transitions
bool wifiSwitchPending = false;
unsigned long deferredWifiConnectAt = 0;
bool apReconfigPending = false;
unsigned long deferredApReconfigAt = 0;
bool rollbackConnectPending = false;
unsigned long deferredRollbackAt = 0;

// Safe WiFi switch staging (test new primary credentials before overwriting NVS)
bool pendingTestActive = false;
bool pendingTestHadPrev = false;
String pendingTestSsid;
String pendingTestPass;

// Active STA target & backup failover state
String activeTargetSsid;
String activeTargetPass;
bool usingBackupWifi = false;
int primaryFailedCycles = 0;
bool nextRetryUseBackup = false;

String lastConnectError;
String lastPortalNotice;

// NVS-persisted brute-force protection for WiFi verification code submissions
int failedAuthCount = 0;
unsigned long authLockoutUntil = 0;

// Non-blocking runtime BOOT-button hold tracking for factory reset
bool bootBtnWasLow = false;
unsigned long bootBtnPressedAt = 0;
bool bootResetHandled = false;

// Cached nearby WiFi networks so opening "/" never triggers a disruptive radio scan
struct ScannedNetwork {
  String ssid;
  int32_t rssi;
  bool secure;
};
ScannedNetwork cachedNetworks[MAX_SCAN_RESULTS];
int cachedNetworkCount = 0;

// Small ring buffer so door & security events during WiFi/WS outages aren't lost.
struct PendingEvent {
  String event;
  String time;
};
const int EVENT_QUEUE_CAP = 12;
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

// ---- Helpers ----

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

// Matches Rust backend's `derive_ap_ssid()` exactly -> "SmartDoor-XXXX".
String deriveApSsid(const String& devId) {
  String raw = devId;
  raw.trim();
  if (raw.startsWith("esp32-") || raw.startsWith("ESP32-")) {
    raw.remove(0, 6);
  }
  String cleaned;
  cleaned.reserve(raw.length());
  for (size_t i = 0; i < raw.length(); i++) {
    char c = raw[i];
    if ((c >= '0' && c <= '9') || (c >= 'A' && c <= 'Z')) {
      cleaned += c;
    } else if (c >= 'a' && c <= 'z') {
      cleaned += (char)(c - 'a' + 'A');
    }
  }
  if (cleaned.isEmpty()) return "SmartDoor-0000";
  if (cleaned.length() > 4) {
    cleaned = cleaned.substring(cleaned.length() - 4);
  }
  return "SmartDoor-" + cleaned;
}

// Strips spaces/hyphens and uppercases ASCII letters so "a7k3 9m2p" and "A7K3-9M2P" both match.
String normalizeCode(const String& raw) {
  String out;
  out.reserve(raw.length());
  for (size_t i = 0; i < raw.length(); i++) {
    char c = raw[i];
    if (c == '-' || c == ' ' || c == '\t' || c == '\r' || c == '\n') continue;
    if (c >= 'a' && c <= 'z') c = (char)(c - 'a' + 'A');
    out += c;
  }
  return out;
}

// Formats normalized 8-char code into canonical "XXXX-XXXX" (9 chars, valid WPA2-PSK passphrase).
String formatWifiCode(const String& norm) {
  if (norm.length() == 8) {
    return norm.substring(0, 4) + "-" + norm.substring(4);
  }
  return norm;
}

bool constantTimeEquals(const String& a, const String& b) {
  size_t lenA = a.length();
  size_t lenB = b.length();
  uint8_t diff = (lenA != lenB) ? 1 : 0;
  size_t minLen = (lenA < lenB) ? lenA : lenB;
  for (size_t i = 0; i < minLen; i++) {
    diff |= (uint8_t)(a[i] ^ b[i]);
  }
  return diff == 0 && lenA > 0;
}

bool isAuthLockedOut(unsigned long& remainingSecsOut) {
  if (authLockoutUntil == 0) {
    remainingSecsOut = 0;
    return false;
  }
  long remainingMs = (long)(authLockoutUntil - millis());
  if (remainingMs <= 0) {
    authLockoutUntil = 0;
    prefs.putUInt("authLockSec", 0);
    remainingSecsOut = 0;
    return false;
  }
  remainingSecsOut = (unsigned long)((remainingMs + 999) / 1000);
  return true;
}

void clearAuthLockoutState() {
  failedAuthCount = 0;
  authLockoutUntil = 0;
  prefs.putInt("authFails", 0);
  prefs.putUInt("authLockSec", 0);
}

String htmlEscape(const String& input) {
  String out;
  out.reserve(input.length() + 16);
  for (size_t i = 0; i < input.length(); i++) {
    char c = input[i];
    switch (c) {
      case '&':  out += F("&amp;"); break;
      case '<':  out += F("&lt;"); break;
      case '>':  out += F("&gt;"); break;
      case '"':  out += F("&quot;"); break;
      case '\'': out += F("&#39;"); break;
      default:   out += c; break;
    }
  }
  return out;
}

void applySoftApConfig() {
  WiFi.softAPConfig(AP_IP, AP_IP, AP_NETMASK);
  String apPass = formatWifiCode(wifiConfigCode);
  bool apOk = false;
  if (!wifiConfigCode.isEmpty() && apPass.length() >= 8) {
    apOk = WiFi.softAP(apSsid.c_str(), apPass.c_str());
    Serial.printf(
      "[AP] Continuous tethering (WPA2-PSK) %s: SSID=\"%s\" IP=%s\n",
      apOk ? "active" : "FAILED",
      apSsid.c_str(),
      WiFi.softAPIP().toString().c_str()
    );
  } else {
    apOk = WiFi.softAP(apSsid.c_str());
    Serial.printf(
      "[AP] Continuous tethering (OPEN - initial setup) %s: SSID=\"%s\" IP=%s\n",
      apOk ? "active" : "FAILED",
      apSsid.c_str(),
      WiFi.softAPIP().toString().c_str()
    );
  }
}

// Persists normalized WiFi verification code to NVS, reads back to verify durability,
// and schedules WPA2-PSK SoftAP reconfiguration.
bool saveWifiConfigCode(const String& rawCode) {
  String norm = normalizeCode(rawCode);
  if (norm.isEmpty() || norm.length() > 32) return false;
  if (norm == wifiConfigCode) return true;

  size_t written = prefs.putString("wifiCode", norm);
  if (written == 0) {
    Serial.println("[NVS] Failed to persist wifiCode");
    return false;
  }
  String readBack = prefs.getString("wifiCode", "");
  if (readBack != norm) {
    Serial.println("[NVS] Verification read-back mismatch for wifiCode");
    return false;
  }

  wifiConfigCode = norm;
  clearAuthLockoutState();
  apReconfigPending = true;
  deferredApReconfigAt = millis() + 250;
  Serial.println("[NVS] Stored WiFi verification code — scheduling WPA2 SoftAP update");
  return true;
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

// ---- LCD helpers ----

void showLcdLine(int row, const char* text) {
#if USE_LCD
  lcd.setCursor(0, row);
  lcd.print(text);
  for (int i = strlen(text); i < 16; i++) lcd.print(' ');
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
  String line;
  if (WiFi.status() == WL_CONNECTED) {
    line = String(WiFi.RSSI()) + "dBm " + WiFi.localIP().toString();
  } else if (staConnecting) {
    line = " Joining WiFi..";
  } else {
    // "SmartDoor-XXXX" (14 chars) fits beside the WiFi icon on a 16-char LCD
    line = " " + apSsid;
  }
  if (line.length() > 15) line = line.substring(0, 15);
  lcd.print(line);
  for (int i = line.length(); i < 15; i++) lcd.print(' ');
#endif
}

// ---- Forward declarations needed by WiFi/reset helpers ----
void sendEventNow(const String& eventName, const String& timestamp);
void enqueueEvent(const char* eventName);

// ---- WiFi scanning & STA management ----

void scanNearbyNetworks() {
  int found = WiFi.scanNetworks(false, false, false, 120);
  cachedNetworkCount = 0;
  if (found <= 0) {
    WiFi.scanDelete();
    return;
  }

  for (int i = 0; i < found; i++) {
    String ssid = WiFi.SSID(i);
    if (ssid.isEmpty() || ssid == apSsid) continue;
    int32_t rssi = WiFi.RSSI(i);
    bool secure = (WiFi.encryptionType(i) != WIFI_AUTH_OPEN);

    // Deduplicate mesh/multi-AP SSIDs by keeping the strongest RSSI
    int existingIdx = -1;
    for (int j = 0; j < cachedNetworkCount; j++) {
      if (cachedNetworks[j].ssid == ssid) {
        existingIdx = j;
        break;
      }
    }
    if (existingIdx >= 0) {
      if (rssi > cachedNetworks[existingIdx].rssi) {
        cachedNetworks[existingIdx].rssi = rssi;
        cachedNetworks[existingIdx].secure = secure;
      }
    } else if (cachedNetworkCount < MAX_SCAN_RESULTS) {
      cachedNetworks[cachedNetworkCount].ssid = ssid;
      cachedNetworks[cachedNetworkCount].rssi = rssi;
      cachedNetworks[cachedNetworkCount].secure = secure;
      cachedNetworkCount++;
    }
  }

  // Insertion sort strongest RSSI first
  for (int i = 1; i < cachedNetworkCount; i++) {
    ScannedNetwork key = cachedNetworks[i];
    int j = i - 1;
    while (j >= 0 && cachedNetworks[j].rssi < key.rssi) {
      cachedNetworks[j + 1] = cachedNetworks[j];
      j--;
    }
    cachedNetworks[j + 1] = key;
  }

  WiFi.scanDelete();
}

void markPortalActivity() {
  portalActiveRecently = true;
  lastPortalActivityAt = millis();
}

void startStaConnectTarget(const String& ssid, const String& pass, bool isBackup) {
  if (ssid.isEmpty()) {
    staConnecting = false;
    return;
  }

  if (wsConnected) {
    webSocket.disconnect();
    wsConnected = false;
    wsAuthed = false;
  }

  wasWifiConnected = false;
  activeTargetSsid = ssid;
  activeTargetPass = pass;
  usingBackupWifi = isBackup;
  staConnecting = true;
  staAttemptStartedAt = millis();
  lastWifiAttemptAt = staAttemptStartedAt;

  Serial.println(
    "[WiFi] Connecting STA to \"" + ssid + "\"" +
    (isBackup ? " [backup]" : (pendingTestActive ? " [testing]" : "")) +
    " (SoftAP stays active)"
  );
  WiFi.disconnect(false, false);
  if (pass.isEmpty()) {
    WiFi.begin(ssid.c_str());
  } else {
    WiFi.begin(ssid.c_str(), pass.c_str());
  }
}

void startStaConnect() {
  if (pendingTestActive && !pendingTestSsid.isEmpty()) {
    startStaConnectTarget(pendingTestSsid, pendingTestPass, false);
  } else if (nextRetryUseBackup && !backupSsid.isEmpty()) {
    nextRetryUseBackup = false;
    startStaConnectTarget(backupSsid, backupPass, true);
  } else if (!savedSsid.isEmpty()) {
    startStaConnectTarget(savedSsid, savedPass, false);
  } else if (!backupSsid.isEmpty()) {
    startStaConnectTarget(backupSsid, backupPass, true);
  }
}

// Imports legacy WiFiManager credentials from ESP-IDF STA NVS on first boot after firmware upgrade.
void migrateLegacyWifiCredsIfNeeded() {
  if (!savedSsid.isEmpty()) return;

  wifi_config_t conf;
  memset(&conf, 0, sizeof(conf));
  if (esp_wifi_get_config(WIFI_IF_STA, &conf) != ESP_OK) return;

  char ssidBuf[33];
  char passBuf[65];
  memcpy(ssidBuf, conf.sta.ssid, 32);
  ssidBuf[32] = '\0';
  memcpy(passBuf, conf.sta.password, 64);
  passBuf[64] = '\0';

  String legacySsid = String(ssidBuf);
  if (legacySsid.isEmpty()) return;

  savedSsid = legacySsid;
  savedPass = String(passBuf);
  prefs.putString("wifiSsid", savedSsid);
  prefs.putString("wifiPass", savedPass);
  Serial.println("[WiFi] Migrated existing WiFi credentials for \"" + savedSsid + "\"");
}

void factoryResetDevice() {
  Serial.println("[RESET] BOOT held 3s — factory resetting WiFi credentials and verification code");

  // Best-effort instant tamper notification to owner before disconnecting & wiping credentials
  if (wsAuthed && wsConnected) {
    sendEventNow("FACTORY_RESET", isoTimestamp());
    for (int i = 0; i < 15; i++) {
      webSocket.loop();
      delay(10);
    }
    webSocket.disconnect();
  } else if (wsConnected) {
    webSocket.disconnect();
  }

  wsConnected = false;
  wsAuthed = false;
  wasWifiConnected = false;
  staConnecting = false;
  wifiSwitchPending = false;
  apReconfigPending = false;
  rollbackConnectPending = false;
  pendingTestActive = false;
  pendingTestHadPrev = false;
  usingBackupWifi = false;
  primaryFailedCycles = 0;
  nextRetryUseBackup = false;

  WiFi.disconnect(false, true);

  prefs.remove("wifiCode");
  prefs.remove("pendingClaim");
  prefs.remove("wifiSsid");
  prefs.remove("wifiPass");
  prefs.remove("bakSsid");
  prefs.remove("bakPass");
  prefs.remove("deviceName");
  clearAuthLockoutState();

  wifiConfigCode = "";
  pendingClaimCode = "";
  savedSsid = "";
  savedPass = "";
  backupSsid = "";
  backupPass = "";
  pendingTestSsid = "";
  pendingTestPass = "";
  activeTargetSsid = "";
  activeTargetPass = "";
  deviceName = "";
  lastConnectError = "";
  lastPortalNotice = "";

  // Fresh device token for the next pairing session
  deviceToken = generateToken();
  prefs.putString("deviceToken", deviceToken);

  // Switch SoftAP back to OPEN for initial setup
  applySoftApConfig();
  showLine2("Factory reset!");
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

void sendWifiCodeAck(const String& requestId) {
  JsonDocument doc;
  doc["type"] = "wifi_code_ack";
  doc["requestId"] = requestId;
  Serial.println("[WS] Sending wifi_code_ack for " + requestId);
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
        String name = String(doc["name"] | "");
        Serial.println("[WS] Pairing claimed! Device name: " + name);
        if (!name.isEmpty()) {
          deviceName = name;
          prefs.putString("deviceName", deviceName);
        }
        const char* code = doc["wifiConfigCode"] | "";
        if (code[0] != '\0') {
          saveWifiConfigCode(String(code));
        }
        pendingClaimCode = "";
        prefs.remove("pendingClaim");
        wsAuthed = true;
        alarmed = doc["alarmed"] | true;
        showAlarmRow(alarmed);
        flushPendingEvents();
      } else if (strcmp(msgType, "claim_error") == 0) {
        String errMsg = String(doc["error"] | "unknown");
        Serial.println("[WS] Pairing claim rejected: " + errMsg);
        pendingClaimCode = "";
        prefs.remove("pendingClaim");
        lastConnectError = "Pairing rejected: " + errMsg;
        showLine2("Claim failed");
      } else if (strcmp(msgType, "state") == 0) {
        wsAuthed = true;
        alarmed = doc["alarmed"] | true;
        const char* name = doc["deviceName"] | "";
        if (name[0] != '\0' && deviceName != name) {
          deviceName = String(name);
          prefs.putString("deviceName", deviceName);
        }
        const char* code = doc["wifiConfigCode"] | "";
        if (code[0] != '\0') {
          saveWifiConfigCode(String(code));
        }
        showAlarmRow(alarmed);
        flushPendingEvents();
      } else if (strcmp(msgType, "set_wifi_code") == 0) {
        String newCode = String(doc["wifiConfigCode"] | "");
        String reqId = String(doc["requestId"] | "");
        if (!newCode.isEmpty() && !reqId.isEmpty() && saveWifiConfigCode(newCode)) {
          sendWifiCodeAck(reqId);
        } else {
          Serial.println("[WS] Ignored invalid or unpersistable set_wifi_code frame");
        }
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
    "[WS] Configured target %s://%s:%u%s (TLS CA verify=%s)\n",
    useSSL ? "wss" : "ws",
    host.c_str(),
    port,
    path.c_str(),
    (useSSL && VERIFY_TLS_CA) ? "ON" : "OFF"
  );

  webSocket.onEvent(onWebSocketEvent);
  webSocket.setReconnectInterval(3000);
  // Active ping/pong heartbeat detects half-open TCP drops quickly on ESP32 TLS sockets.
  webSocket.enableHeartbeat(15000, 5000, 2);

  if (useSSL) {
#if VERIFY_TLS_CA
    // Pin verified Root CAs (GTS Root R4, GlobalSign Root CA, ISRG Root X1, USERTrust RSA)
    webSocket.beginSslWithCA(host.c_str(), port, path.c_str(), ROOT_CA_BUNDLE, "");
#else
    webSocket.beginSSL(host.c_str(), port, path.c_str(), "", "");
#endif
  } else {
    webSocket.begin(host.c_str(), port, path.c_str(), "");
  }
}

void publishStatus(bool isOpen) {
  Serial.println(isOpen ? "Door: OPEN" : "Door: CLOSED");
  if (!row1ShowingWifi) showDoorRow(isOpen);
  enqueueEvent(isOpen ? "DOOR_OPEN" : "DOOR_CLOSE");
}

// ---- Continuous Captive Portal HTTP Server ----

String buildPageHeader(const String& title) {
  String html;
  html.reserve(1024);
  html += F("<!doctype html><html><head><meta charset='utf-8'>"
            "<meta name='viewport' content='width=device-width,initial-scale=1'>"
            "<title>");
  html += htmlEscape(title);
  html += F("</title><style>"
            "*{box-sizing:border-box}"
            "body{font-family:-apple-system,system-ui,Segoe UI,Roboto,sans-serif;background:#f4f4f5;color:#18181b;margin:0;padding:16px}"
            ".card{max-width:440px;margin:0 auto;background:#fff;border:1px solid #e4e4e7;border-radius:12px;padding:20px;box-shadow:0 1px 3px rgba(0,0,0,.05)}"
            "h1{font-size:20px;margin:0 0 4px}p.sub{color:#71717a;font-size:13px;margin:0 0 14px}"
            ".meta{background:#fafafa;border:1px solid #e4e4e7;border-radius:8px;padding:10px 12px;font-size:12px;margin-bottom:14px;line-height:1.55}"
            ".badge{display:inline-block;padding:2px 8px;border-radius:999px;font-size:11px;font-weight:600}"
            ".ok{background:#dcfce7;color:#166534}.warn{background:#fef3c7;color:#92400e}.err{background:#fee2e2;color:#991b1b}"
            "label{display:block;font-size:13px;font-weight:600;margin:12px 0 4px}"
            "label.chk{display:flex;align-items:center;gap:8px;font-weight:500;margin-top:10px}"
            "input[type=text],input[type=password]{width:100%;padding:10px 12px;border:1px solid #d4d4d8;border-radius:8px;font-size:15px}"
            "input.code{font-family:ui-monospace,SFMono-Regular,Menlo,monospace;text-transform:uppercase;letter-spacing:1px}"
            "button,.btn{display:inline-block;width:100%;padding:11px 14px;border:0;border-radius:8px;background:#18181b;color:#fff;font-size:15px;font-weight:600;cursor:pointer;text-align:center;text-decoration:none;margin-top:14px}"
            "button.sec,.btn.sec{background:#f4f4f5;color:#18181b;border:1px solid #d4d4d8;font-size:13px;padding:7px 10px;width:auto;margin-top:6px}"
            ".nets{display:flex;flex-wrap:wrap;gap:6px;margin:6px 0 4px}"
            ".net{background:#f4f4f5;border:1px solid #d4d4d8;border-radius:6px;padding:5px 8px;font-size:12px;color:#18181b;cursor:pointer;width:auto;margin:0;font-weight:500}"
            ".alert{border-radius:8px;padding:10px 12px;font-size:13px;margin-bottom:12px}"
            ".alert-err{background:#fef2f2;border:1px solid #fecaca;color:#991b1b}"
            ".alert-info{background:#eff6ff;border:1px solid #bfdbfe;color:#1e40af}"
            "details{margin-top:14px;border-top:1px solid #e4e4e7;padding-top:10px;font-size:13px}"
            "summary{cursor:pointer;color:#52525b;font-weight:500}"
            ".hint{font-size:12px;color:#71717a;margin-top:4px}"
            "</style></head><body><div class='card'>");
  return html;
}

void sendNoStoreHtml(int statusCode, const String& html) {
  portalServer.sendHeader("Cache-Control", "no-store, no-cache, must-revalidate");
  portalServer.sendHeader("Pragma", "no-cache");
  portalServer.send(statusCode, "text/html; charset=utf-8", html);
}

void sendNoStoreJson(int statusCode, const JsonDocument& doc) {
  String out;
  serializeJson(doc, out);
  portalServer.sendHeader("Cache-Control", "no-store, no-cache, must-revalidate");
  portalServer.send(statusCode, "application/json", out);
}

void handlePortalRoot() {
  markPortalActivity();
  bool isLocked = !wifiConfigCode.isEmpty();
  unsigned long lockSecs = 0;
  bool lockedOut = isAuthLockedOut(lockSecs);

  String heading = deviceName.isEmpty() ? apSsid : ("SmartDoor · " + deviceName);
  String html = buildPageHeader(heading);

  html += F("<h1>");
  html += htmlEscape(heading);
  html += F("</h1><p class='sub'>");
  if (isLocked) {
    html += F("Enter the owner WiFi Verification Code to update primary or backup WiFi. New credentials are tested before replacing working settings.");
  } else {
    html += F("Connect this SmartDoor to your WiFi and enter the 6-digit pairing code from the dashboard.");
  }
  html += F("</p>");

  // Live device status summary box
  html += F("<div class='meta'><strong>Device ID:</strong> <code>");
  html += htmlEscape(deviceId);
  html += F("</code> · <strong>AP:</strong> <code>");
  html += htmlEscape(apSsid);
  html += F("</code><br><strong>WiFi:</strong> ");
  if (WiFi.status() == WL_CONNECTED) {
    html += F("<span class='badge ok'>Connected</span> ");
    html += htmlEscape(activeTargetSsid.isEmpty() ? savedSsid : activeTargetSsid);
    if (usingBackupWifi) html += F(" (backup)");
    html += F(" (");
    html += WiFi.localIP().toString();
    html += F(", ");
    html += String(WiFi.RSSI());
    html += F(" dBm)");
  } else if (staConnecting) {
    html += F("<span class='badge warn'>Connecting</span> ");
    html += htmlEscape(activeTargetSsid);
  } else if (!savedSsid.isEmpty()) {
    html += F("<span class='badge err'>Offline</span> ");
    html += htmlEscape(savedSsid);
  } else {
    html += F("<span class='badge warn'>Not configured</span>");
  }
  if (!backupSsid.isEmpty()) {
    html += F("<br><strong>Backup WiFi:</strong> ");
    html += htmlEscape(backupSsid);
  }
  html += F("<br><strong>Server:</strong> ");
  if (wsAuthed && wsConnected) {
    html += F("<span class='badge ok'>Online (TLS Verified)</span>");
  } else if (wsConnected) {
    html += F("<span class='badge warn'>Authenticating</span>");
  } else {
    html += F("<span class='badge err'>Disconnected</span>");
  }
  html += F("<br><strong>Protection:</strong> ");
  html += isLocked
    ? F("<span class='badge ok'>WPA2 + Owner Code</span>")
    : F("<span class='badge warn'>Open — Initial Setup</span>");
  html += F("</div>");

  if (lockedOut) {
    html += F("<div class='alert alert-err'>Too many invalid verification codes. Try again in ");
    html += String(lockSecs);
    html += F("s (persisted across reboots).</div>");
  }

  if (!lastPortalNotice.isEmpty()) {
    html += F("<div class='alert alert-info'>");
    html += htmlEscape(lastPortalNotice);
    html += F("</div>");
  }

  if (!lastConnectError.isEmpty()) {
    html += F("<div class='alert alert-err'>");
    html += htmlEscape(lastConnectError);
    html += F("</div>");
  }

  html += F("<form method='POST' action='/save' autocomplete='off'>");

  if (isLocked) {
    html += F("<label for='verifyCode'>WiFi Verification Code (required)</label>"
              "<input id='verifyCode' name='verifyCode' type='text' class='code' "
              "placeholder='XXXX-XXXX' maxlength='16' required>"
              "<div class='hint'>Same code as this AP&apos;s WPA2 password. Visible on the owner&apos;s Devices page (cached offline in the app).</div>");
  }

  html += F("<label for='ssid'>Primary WiFi Network (SSID)</label>"
            "<input id='ssid' name='ssid' type='text' maxlength='32' required placeholder='Select below or type SSID' value='");
  html += htmlEscape(savedSsid);
  html += F("'>");

  html += F("<div id='nets' class='nets'>");
  for (int i = 0; i < cachedNetworkCount; i++) {
    html += F("<button type='button' class='net' onclick=\"pickSsid(this.dataset.s)\" data-s=\"");
    html += htmlEscape(cachedNetworks[i].ssid);
    html += F("\">");
    html += htmlEscape(cachedNetworks[i].ssid);
    html += F(" (");
    html += String(cachedNetworks[i].rssi);
    html += cachedNetworks[i].secure ? F(" dBm, lock)") : F(" dBm)");
    html += F("</button>");
  }
  html += F("</div><button type='button' class='sec' id='scanBtn' onclick='rescan()'>Scan nearby WiFi</button>");

  html += F("<label for='pass'>Primary WiFi Password</label>"
            "<input id='pass' name='pass' type='password' maxlength='64' placeholder='Leave blank for open network (or to keep current when only editing backup)'>");

  // Optional Backup / Fallback WiFi slot
  html += F("<details><summary>Backup / fallback WiFi (optional");
  if (!backupSsid.isEmpty()) {
    html += F(": ");
    html += htmlEscape(backupSsid);
  }
  html += F(")</summary>"
            "<label for='backupSsid'>Backup WiFi SSID</label>"
            "<input id='backupSsid' name='backupSsid' type='text' maxlength='32' placeholder='e.g. secondary router or hotspot' value='");
  html += htmlEscape(backupSsid);
  html += F("'><label for='backupPass'>Backup WiFi Password</label>"
            "<input id='backupPass' name='backupPass' type='password' maxlength='64' placeholder='Leave blank to keep existing or open network'>"
            "<label class='chk'><input type='checkbox' name='clearBackup' value='1'> Clear saved backup WiFi</label>"
            "<div class='hint'>ESP32 fails over to this backup WiFi automatically if the primary WiFi stays unreachable.</div></details>");

  if (!isLocked) {
    html += F("<label for='claimCode'>6-Digit Pairing Code (from dashboard)</label>"
              "<input id='claimCode' name='claimCode' type='text' class='code' maxlength='8' "
              "placeholder='e.g. 123456' value='");
    html += htmlEscape(pendingClaimCode);
    html += F("'><div class='hint'>After pairing, this AP automatically locks with WPA2 using the owner&apos;s WiFi Verification Code.</div>");
  } else {
    html += F("<details><summary>Re-pair to another account (optional)</summary>"
              "<label for='claimCode'>New 6-Digit Pairing Code</label>"
              "<input id='claimCode' name='claimCode' type='text' class='code' maxlength='8' placeholder='Leave blank to keep current account'>"
              "<div class='hint'>Still requires the current WiFi Verification Code above.</div></details>");
  }

  html += F("<button type='submit'>");
  html += isLocked ? F("Verify &amp; Test WiFi") : F("Save &amp; Connect");
  html += F("</button></form>");

  html += F("<script>"
            "function pickSsid(s){document.getElementById('ssid').value=s;}"
            "async function rescan(){"
            "const b=document.getElementById('scanBtn'),c=document.getElementById('nets');"
            "b.disabled=true;b.textContent='Scanning...';"
            "try{const r=await fetch('/scan');const arr=await r.json();c.innerHTML='';"
            "arr.forEach(n=>{const x=document.createElement('button');x.type='button';x.className='net';"
            "x.textContent=n.ssid+' ('+n.rssi+' dBm'+(n.secure?', lock':'')+')';"
            "x.onclick=()=>pickSsid(n.ssid);c.appendChild(x);});"
            "if(!arr.length)c.textContent='No networks found.';}"
            "catch(e){c.textContent='Scan failed — type SSID manually.';}"
            "b.disabled=false;b.textContent='Scan nearby WiFi';}"
            "</script></div></body></html>");

  sendNoStoreHtml(200, html);
}

void handlePortalScan() {
  markPortalActivity();
  scanNearbyNetworks();

  JsonDocument doc;
  JsonArray arr = doc.to<JsonArray>();
  for (int i = 0; i < cachedNetworkCount; i++) {
    JsonObject obj = arr.add<JsonObject>();
    obj["ssid"] = cachedNetworks[i].ssid;
    obj["rssi"] = cachedNetworks[i].rssi;
    obj["secure"] = cachedNetworks[i].secure;
  }
  sendNoStoreJson(200, doc);
}

void handlePortalStatus() {
  markPortalActivity();
  JsonDocument doc;
  doc["deviceId"] = deviceId;
  doc["apSsid"] = apSsid;
  doc["deviceName"] = deviceName;
  doc["paired"] = !wifiConfigCode.isEmpty();
  doc["ssid"] = activeTargetSsid.isEmpty() ? savedSsid : activeTargetSsid;
  doc["backupSsid"] = backupSsid;
  doc["usingBackup"] = usingBackupWifi;
  doc["testingNewWifi"] = pendingTestActive || wifiSwitchPending;
  doc["wifiConnected"] = (WiFi.status() == WL_CONNECTED);
  doc["wifiConnecting"] = staConnecting || wifiSwitchPending || rollbackConnectPending;
  doc["ip"] = (WiFi.status() == WL_CONNECTED) ? WiFi.localIP().toString() : "";
  doc["rssi"] = (WiFi.status() == WL_CONNECTED) ? WiFi.RSSI() : 0;
  doc["wsConnected"] = wsConnected;
  doc["wsAuthed"] = wsAuthed;
  doc["lastError"] = lastConnectError;
  doc["notice"] = lastPortalNotice;
  sendNoStoreJson(200, doc);
}

void handlePortalSave() {
  markPortalActivity();
  bool isLocked = !wifiConfigCode.isEmpty();

  // 1. Enforce NVS-backed brute-force lockout before checking code
  unsigned long lockSecs = 0;
  if (isLocked && isAuthLockedOut(lockSecs)) {
    String html = buildPageHeader("Temporarily locked");
    html += F("<h1>Too many attempts</h1><div class='alert alert-err'>Please wait ");
    html += String(lockSecs);
    html += F(" seconds before trying again.</div><a class='btn' href='/'>Back</a></div></body></html>");
    sendNoStoreHtml(429, html);
    return;
  }

  // 2. Strictly verify owner WiFi Verification Code BEFORE modifying any settings
  if (isLocked) {
    String submittedNorm = normalizeCode(portalServer.arg("verifyCode"));
    if (!constantTimeEquals(submittedNorm, wifiConfigCode)) {
      failedAuthCount++;
      prefs.putInt("authFails", failedAuthCount);
      Serial.printf("[PORTAL] Invalid WiFi verification code attempt (total=%d)\n", failedAuthCount);

      String html = buildPageHeader("Verification failed");
      html += F("<h1>Verification failed</h1>");
      if (failedAuthCount % MAX_AUTH_FAILURES == 0) {
        uint32_t tier = (uint32_t)(failedAuthCount / MAX_AUTH_FAILURES);
        uint32_t shift = (tier > 0) ? (tier - 1) : 0;
        if (shift > 4) shift = 4;
        uint32_t lockDurationSec = BASE_AUTH_LOCKOUT_SECS << shift;
        if (lockDurationSec > MAX_AUTH_LOCKOUT_SECS) lockDurationSec = MAX_AUTH_LOCKOUT_SECS;

        prefs.putUInt("authLockSec", lockDurationSec);
        authLockoutUntil = millis() + (unsigned long)lockDurationSec * 1000UL;
        enqueueEvent("WIFI_AUTH_FAILED");

        html += F("<div class='alert alert-err'>Invalid WiFi verification code. Locked for ");
        html += String(lockDurationSec);
        html += F(" seconds (owner alerted).</div>");
      } else {
        int remainingTries = MAX_AUTH_FAILURES - (failedAuthCount % MAX_AUTH_FAILURES);
        html += F("<div class='alert alert-err'>Invalid WiFi verification code. Existing WiFi settings were not changed. (");
        html += String(remainingTries);
        html += F(" attempts before lockout)</div>");
      }
      html += F("<p class='hint'>Check the owner&apos;s Devices page in SmartDoor for this device&apos;s WiFi Verification Code.</p>"
                "<a class='btn' href='/'>Try again</a></div></body></html>");
      sendNoStoreHtml(403, html);
      return;
    }

    clearAuthLockoutState();
  }

  // 3. Validate primary & optional backup WiFi credentials
  String ssid = portalServer.arg("ssid");
  String pass = portalServer.arg("pass");
  String claim = portalServer.arg("claimCode");
  String bakSsid = portalServer.arg("backupSsid");
  String bakPass = portalServer.arg("backupPass");
  bool clearBackup = (portalServer.arg("clearBackup") == "1");
  ssid.trim();
  claim.trim();
  bakSsid.trim();

  if (ssid.isEmpty() || ssid.length() > 32 || pass.length() > 64 ||
      bakSsid.length() > 32 || bakPass.length() > 64) {
    String html = buildPageHeader("Invalid WiFi settings");
    html += F("<h1>Invalid WiFi settings</h1>"
              "<div class='alert alert-err'>SSIDs must be 1–32 characters and passwords up to 64 characters.</div>"
              "<a class='btn' href='/'>Back</a></div></body></html>");
    sendNoStoreHtml(400, html);
    return;
  }

  // 4. Update optional Backup WiFi immediately (non-disruptive)
  if (clearBackup) {
    backupSsid = "";
    backupPass = "";
    prefs.remove("bakSsid");
    prefs.remove("bakPass");
    Serial.println("[WiFi] Cleared backup WiFi");
  } else if (!bakSsid.isEmpty()) {
    bool sameBackup = (bakSsid == backupSsid);
    backupSsid = bakSsid;
    if (!bakPass.isEmpty() || !sameBackup) {
      backupPass = bakPass;
    }
    prefs.putString("bakSsid", backupSsid);
    prefs.putString("bakPass", backupPass);
    Serial.println("[WiFi] Saved backup WiFi \"" + backupSsid + "\"");
  }

  if (!claim.isEmpty()) {
    pendingClaimCode = claim;
    prefs.putString("pendingClaim", pendingClaimCode);
  }

  // If user kept the same primary SSID and left password blank while already configured, preserve savedPass
  String effectivePass = pass;
  bool primaryChanged = (ssid != savedSsid) || (!pass.isEmpty() && pass != savedPass);
  if (ssid == savedSsid && pass.isEmpty() && !savedSsid.isEmpty()) {
    effectivePass = savedPass;
    primaryChanged = false;
  }

  lastConnectError = "";
  lastPortalNotice = "";

  // 5. Stage primary WiFi for safe connection test (only commit to NVS once connected;
  //    auto-roll back to previous working WiFi if the new credentials fail).
  if (primaryChanged || WiFi.status() != WL_CONNECTED || !claim.isEmpty()) {
    pendingTestActive = true;
    pendingTestHadPrev = !savedSsid.isEmpty() && (ssid != savedSsid || effectivePass != savedPass);
    pendingTestSsid = ssid;
    pendingTestPass = effectivePass;
    primaryFailedCycles = 0;
    nextRetryUseBackup = false;
    rollbackConnectPending = false;
    wifiSwitchPending = true;
    deferredWifiConnectAt = millis() + 400; // allow HTTP response to flush before STA switches channel
  } else {
    lastPortalNotice = "Backup WiFi settings updated.";
  }

  String html = buildPageHeader("Updating WiFi...");
  html += F("<h1>Updating WiFi</h1><div class='alert alert-info' id='st'>");
  if (!wifiSwitchPending) {
    html += F("Saved backup WiFi settings. Primary WiFi unchanged.");
  } else {
    html += isLocked ? F("Verified. Testing connection to <strong>") : F("Saved. Testing connection to <strong>");
    html += htmlEscape(ssid);
    html += F("</strong>...");
    if (pendingTestHadPrev) {
      html += F(" (will automatically roll back to ");
      html += htmlEscape(savedSsid);
      html += F(" if unreachable)");
    }
  }
  html += F("</div><p class='hint'>If your phone disconnects from <strong>");
  html += htmlEscape(apSsid);
  html += F("</strong> while the ESP32 changes radio channel, reconnect to your home WiFi and check the SmartDoor dashboard.</p>"
            "<a class='btn sec' href='/'>Back to setup</a>"
            "<script>"
            "async function poll(){"
            "try{const r=await fetch('/api/status');const s=await r.json();const el=document.getElementById('st');"
            "if(!s.testingNewWifi&&s.lastError){el.className='alert alert-err';el.textContent=s.lastError;return;}"
            "if(!s.testingNewWifi&&s.wifiConnected&&s.wsAuthed){el.className='alert alert-info';el.textContent='Connected to '+s.ssid+' ('+s.ip+') — Server Online!';return;}"
            "if(!s.testingNewWifi&&s.wifiConnected){el.textContent='Connected to '+s.ssid+' ('+s.ip+') — connecting to server...';}"
            "}catch(e){}"
            "setTimeout(poll,2000);}"
            "if(");
  html += wifiSwitchPending ? F("true") : F("false");
  html += F(")setTimeout(poll,1500);</script></div></body></html>");
  sendNoStoreHtml(200, html);
}

void handleCaptiveRedirect() {
  markPortalActivity();
  portalServer.sendHeader("Cache-Control", "no-store");
  portalServer.sendHeader("Location", String("http://") + AP_IP.toString() + "/", true);
  portalServer.send(302, "text/plain", "");
}

void handleNotFound() {
  handleCaptiveRedirect();
}

void startContinuousPortal() {
  applySoftApConfig();

  dnsServer.setErrorReplyCode(DNSReplyCode::NoError);
  dnsServer.start(DNS_PORT, "*", AP_IP);

  portalServer.on("/", HTTP_GET, handlePortalRoot);
  portalServer.on("/save", HTTP_POST, handlePortalSave);
  portalServer.on("/scan", HTTP_GET, handlePortalScan);
  portalServer.on("/api/status", HTTP_GET, handlePortalStatus);
  portalServer.on("/favicon.ico", HTTP_GET, []() { portalServer.send(204); });

  // Common Android / iOS / Windows captive portal detection URLs
  portalServer.on("/generate_204", HTTP_GET, handleCaptiveRedirect);
  portalServer.on("/gen_204", HTTP_GET, handleCaptiveRedirect);
  portalServer.on("/hotspot-detect.html", HTTP_GET, handleCaptiveRedirect);
  portalServer.on("/library/test/success.html", HTTP_GET, handleCaptiveRedirect);
  portalServer.on("/ncsi.txt", HTTP_GET, handleCaptiveRedirect);
  portalServer.on("/connecttest.txt", HTTP_GET, handleCaptiveRedirect);
  portalServer.on("/redirect", HTTP_GET, handleCaptiveRedirect);
  portalServer.on("/fwlink", HTTP_GET, handleCaptiveRedirect);
  portalServer.onNotFound(handleNotFound);

  portalServer.begin();
}

// Holding BOOT (GPIO0) for 3s at power-on factory-resets the device.
bool setupButtonHeldAtBoot() {
  pinMode(SETUP_BUTTON_PIN, INPUT_PULLUP);
  if (digitalRead(SETUP_BUTTON_PIN) != LOW) return false;
  unsigned long start = millis();
  while (digitalRead(SETUP_BUTTON_PIN) == LOW) {
    if (millis() - start >= BOOT_RESET_HOLD_MS) return true;
    delay(10);
  }
  return false;
}

void pollBootResetButton() {
  bool isLow = (digitalRead(SETUP_BUTTON_PIN) == LOW);
  if (isLow) {
    if (!bootBtnWasLow) {
      bootBtnWasLow = true;
      bootBtnPressedAt = millis();
      bootResetHandled = false;
    } else if (!bootResetHandled && (millis() - bootBtnPressedAt >= BOOT_RESET_HOLD_MS)) {
      bootResetHandled = true;
      factoryResetDevice();
    }
  } else {
    bootBtnWasLow = false;
    bootResetHandled = false;
  }
}

// ---- Arduino entrypoints ----

void setup() {
  Serial.begin(115200);

  pinMode(LOCK_LED_PIN, OUTPUT);
  pinMode(HALL_PIN, INPUT_PULLUP);
  pinMode(BUZZER_PIN, OUTPUT);
  pinMode(SETUP_BUTTON_PIN, INPUT_PULLUP);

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
  apSsid = deriveApSsid(deviceId);

  deviceToken = prefs.getString("deviceToken", "");
  if (deviceToken.isEmpty()) {
    deviceToken = generateToken();
    prefs.putString("deviceToken", deviceToken);
  }
  deviceName       = prefs.getString("deviceName", "");
  pendingClaimCode = prefs.getString("pendingClaim", "");
  wifiConfigCode   = normalizeCode(prefs.getString("wifiCode", ""));
  savedSsid        = prefs.getString("wifiSsid", "");
  savedPass        = prefs.getString("wifiPass", "");
  backupSsid       = prefs.getString("bakSsid", "");
  backupPass       = prefs.getString("bakPass", "");

  // Restore NVS-persisted lockout state so power-cycling cannot reset brute-force backoff
  failedAuthCount = prefs.getInt("authFails", 0);
  uint32_t persistedLockSec = prefs.getUInt("authLockSec", 0);
  if (persistedLockSec > 0) {
    if (persistedLockSec > MAX_AUTH_LOCKOUT_SECS) persistedLockSec = MAX_AUTH_LOCKOUT_SECS;
    authLockoutUntil = millis() + (unsigned long)persistedLockSec * 1000UL;
    Serial.printf("[AUTH] Restored persisted lockout (%lus) after reboot\n", (unsigned long)persistedLockSec);
  }

  // Always run AP + STA concurrently; manage STA credentials & retries explicitly
  // so dead-router scans never disrupt SoftAP clients configuring new WiFi.
  WiFi.persistent(false);
  WiFi.setAutoReconnect(false);
  WiFi.mode(WIFI_AP_STA);

  if (setupButtonHeldAtBoot()) {
    factoryResetDevice();
  } else {
    migrateLegacyWifiCredsIfNeeded();
  }

  // Run one initial network scan before bringing up the AP so "/" shows nearby SSIDs immediately.
  scanNearbyNetworks();
  startContinuousPortal();
  startWebSocketClient();

  if (!savedSsid.isEmpty() || !backupSsid.isEmpty()) {
    startStaConnect();
  } else {
    Serial.println("[WiFi] No WiFi configured yet — join \"" + apSsid + "\" to set up.");
  }

  lastDoorOpen = digitalRead(HALL_PIN) == HIGH;
  rawDoorSample = lastDoorOpen;
  showDoorRow(lastDoorOpen);
  showLine2((savedSsid.isEmpty() && backupSsid.isEmpty()) ? apSsid.c_str() : "Connecting WiFi");
}

void loop() {
  // 1. Drive the buzzer off the sensor immediately — before any network or portal work —
  //    so it reacts instantly even if WiFi is dead or someone is using the AP portal.
  bool sample = digitalRead(HALL_PIN) == HIGH; // no magnet nearby = door open
  digitalWrite(BUZZER_PIN, (sample && alarmed) ? HIGH : LOW);

  if (sample != rawDoorSample) {
    rawDoorSample = sample;
    lastDoorSampleChange = millis();
  }
  if (sample != lastDoorOpen && (millis() - lastDoorSampleChange >= SENSOR_DEBOUNCE_MS)) {
    lastDoorOpen = sample;
    publishStatus(lastDoorOpen);
  }

  // 2. Non-blocking physical factory-reset check (hold BOOT 3s)
  pollBootResetButton();

  // 3. Service continuous SoftAP captive portal (DNS + HTTP)
  dnsServer.processNextRequest();
  portalServer.handleClient();

  // 4. Deferred WPA2 SoftAP update after receiving/rotating wifiConfigCode over WS
  if (apReconfigPending && (long)(millis() - deferredApReconfigAt) >= 0) {
    apReconfigPending = false;
    applySoftApConfig();
  }

  // 5. Deferred WiFi switch triggered by a verified portal submission
  if (wifiSwitchPending && (long)(millis() - deferredWifiConnectAt) >= 0) {
    wifiSwitchPending = false;
    startStaConnect();
  }

  // 6. Deferred automatic rollback reconnect after a failed primary WiFi test
  if (rollbackConnectPending && (long)(millis() - deferredRollbackAt) >= 0) {
    rollbackConnectPending = false;
    if (!savedSsid.isEmpty()) {
      startStaConnectTarget(savedSsid, savedPass, false);
    }
  }

  // 7. Non-blocking STA connection state machine + safe commit/rollback + WebSocket servicing
  if (WiFi.status() == WL_CONNECTED) {
    if (!wasWifiConnected) {
      wasWifiConnected = true;
      staConnecting = false;
      primaryFailedCycles = 0;

      if (pendingTestActive) {
        bool wasChange = pendingTestHadPrev;
        savedSsid = pendingTestSsid;
        savedPass = pendingTestPass;
        prefs.putString("wifiSsid", savedSsid);
        prefs.putString("wifiPass", savedPass);
        pendingTestActive = false;
        pendingTestHadPrev = false;
        usingBackupWifi = false;
        Serial.println("[WiFi] Verified new WiFi committed to NVS: \"" + savedSsid + "\"");
        if (wasChange) {
          enqueueEvent("WIFI_CHANGED");
        }
      }

      lastConnectError = "";
      Serial.println("[WiFi] Connected, IP=" + WiFi.localIP().toString());
      // Non-blocking background SNTP sync
      configTime(0, 0, "pool.ntp.org");
      showLine2("Connecting WS...");
    }
    webSocket.loop();
  } else {
    if (wasWifiConnected) {
      wasWifiConnected = false;
      wsConnected = false;
      wsAuthed = false;
      lastWifiAttemptAt = millis();
      if (usingBackupWifi) {
        usingBackupWifi = false;
        primaryFailedCycles = 0;
      }
      Serial.println("[WiFi] Connection lost — SoftAP \"" + apSsid + "\" remains active");
    }

    if (staConnecting) {
      if (millis() - staAttemptStartedAt >= WIFI_CONNECT_TIMEOUT_MS) {
        staConnecting = false;
        lastWifiAttemptAt = millis();
        // Stop background STA channel scans immediately so SoftAP stays rock-solid.
        WiFi.disconnect(false, false);

        if (pendingTestActive) {
          String failedSsid = pendingTestSsid;
          bool hadPrev = pendingTestHadPrev;
          pendingTestActive = false;
          pendingTestHadPrev = false;

          if (hadPrev && !savedSsid.isEmpty()) {
            lastConnectError = "Could not connect to \"" + failedSsid + "\" — rolled back to \"" + savedSsid + "\".";
            Serial.println("[WiFi] " + lastConnectError);
            rollbackConnectPending = true;
            deferredRollbackAt = millis() + 500;
          } else {
            lastConnectError = "Could not connect to \"" + failedSsid + "\" — check SSID/password and try again.";
            Serial.println("[WiFi] " + lastConnectError);
          }
        } else {
          lastConnectError = "Could not connect to \"" + activeTargetSsid + "\" — check SSID/password or signal.";
          Serial.println("[WiFi] " + lastConnectError);
          if (!usingBackupWifi) {
            primaryFailedCycles++;
            if (!backupSsid.isEmpty() && primaryFailedCycles >= PRIMARY_FAILOVER_CYCLES) {
              nextRetryUseBackup = true;
              primaryFailedCycles = 0;
              Serial.println("[WiFi] Primary unreachable — next retry will fail over to backup \"" + backupSsid + "\"");
            }
          } else {
            usingBackupWifi = false;
            primaryFailedCycles = 0;
          }
        }
      }
    } else if (!savedSsid.isEmpty() || !backupSsid.isEmpty()) {
      if (portalActiveRecently && (millis() - lastPortalActivityAt >= PORTAL_IDLE_BEFORE_RETRY)) {
        portalActiveRecently = false;
      }
      // Auto-retry dead WiFi only when no phone is actively connected to the SoftAP portal.
      bool portalQuiet = (WiFi.softAPgetStationNum() == 0) && !portalActiveRecently;
      if (portalQuiet && !rollbackConnectPending && (millis() - lastWifiAttemptAt >= WIFI_RETRY_INTERVAL_MS)) {
        startStaConnect();
      }
    }
  }

#if USE_LCD
  // Row 0 alternates between door state and WiFi signal/IP (or unique AP SSID when offline) every 4s.
  if (millis() - lastRow1Cycle > LCD_CYCLE_MS) {
    lastRow1Cycle = millis();
    row1ShowingWifi = !row1ShowingWifi;
    if (row1ShowingWifi) showWifiRow(0);
    else showDoorRow(lastDoorOpen);
  }
#endif

  delay(10); // short yield so portal & webSocket stay snappy without starving idle task
}

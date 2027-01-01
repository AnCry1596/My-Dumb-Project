import type { Device } from "./api";

const STORAGE_KEY = "smartdoor_offline_wifi_codes";

export interface CachedWifiCode {
  id: string;
  deviceId: string;
  name: string;
  apSsid: string;
  wifiConfigCode: string;
  cachedAt: string;
}

export function deriveApSsid(deviceId: string): string {
  const raw = deviceId.trim().replace(/^esp32-/i, "");
  const cleaned = raw.replace(/[^0-9a-zA-Z]/g, "").toUpperCase();
  if (!cleaned) return "SmartDoor-0000";
  const suffix = cleaned.length >= 4 ? cleaned.slice(-4) : cleaned;
  return `SmartDoor-${suffix}`;
}

function escapeWifiQrField(value: string): string {
  return value.replace(/([\\;,:"])/g, "\\$1");
}

export function buildWifiQrPayload(ssid: string, password: string): string {
  return `WIFI:T:WPA;S:${escapeWifiQrField(ssid)};P:${escapeWifiQrField(password)};;`;
}

export function saveOwnedWifiCache(devices: Device[]): CachedWifiCode[] {
  const now = new Date().toISOString();
  const entries: CachedWifiCode[] = devices
    .filter((d) => d.role === "owner" && d.deviceId && d.wifiConfigCode)
    .map((d) => ({
      id: d._id,
      deviceId: d.deviceId,
      name: d.name,
      apSsid: d.apSsid || deriveApSsid(d.deviceId),
      wifiConfigCode: d.wifiConfigCode!,
      cachedAt: now,
    }));

  try {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify(entries));
  } catch {
    // Ignore storage quota/privacy-mode errors
  }
  return entries;
}

export function loadOwnedWifiCache(): CachedWifiCode[] {
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed.filter(
      (item): item is CachedWifiCode =>
        item &&
        typeof item.id === "string" &&
        typeof item.deviceId === "string" &&
        typeof item.name === "string" &&
        typeof item.apSsid === "string" &&
        typeof item.wifiConfigCode === "string"
    );
  } catch {
    return [];
  }
}

export function clearOwnedWifiCache(): void {
  try {
    window.localStorage.removeItem(STORAGE_KEY);
  } catch {
    // Ignore storage errors
  }
}

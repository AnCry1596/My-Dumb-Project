export type ShareRole = "viewer" | "controller";
export type DeviceAccessRole = "owner" | ShareRole;

export interface User {
  id: string;
  email: string;
  name?: string;
}

export interface ScheduleRule {
  day: number; // 0=Sun..6=Sat
  start: string; // "HH:MM"
  end: string; // "HH:MM"
}

export interface SharedUser {
  userId: string;
  email: string;
  name?: string;
  role: ShareRole;
  addedAt: string;
}

export interface Device {
  _id: string;
  deviceId: string;
  ownerId: string;
  ownerEmail?: string;
  ownerName?: string;
  name: string;
  claimCode?: string;
  wifiConfigCode?: string;
  apSsid?: string;
  createdAt: string;
  alarmed: boolean;
  timezoneOffsetMinutes: number;
  scheduleRules: ScheduleRule[];
  tempOverrideUntil?: string;
  tempOverrideAlarmed?: boolean;
  lastSeenAt?: string;
  currentlyAlarmed: boolean;
  online: boolean;
  role: DeviceAccessRole;
  sharedWith: SharedUser[];
}

export interface DoorLog {
  _id: string;
  time: string;
  event: string;
  alarm: boolean;
  deviceId: string;
  deviceName: string;
  deviceRole: DeviceAccessRole;
}

export interface LogsResponse {
  logs: DoorLog[];
  total: number;
  page: number;
  pageSize: number;
}

export interface PublicConfig {
  vapidPublicKey: string | null;
}

export class ApiError extends Error {
  status: number;
  constructor(status: number, message: string) {
    super(message);
    this.status = status;
  }
}

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  const res = await fetch(path, {
    credentials: "include",
    cache: "no-store",
    ...init,
    headers: {
      ...(init?.body ? { "Content-Type": "application/json" } : {}),
      ...(init?.headers ?? {}),
    },
  });

  if (!res.ok) {
    const body = await res.json().catch(() => ({}));
    const message =
      typeof body?.error === "string" && body.error
        ? body.error
        : `Request failed (HTTP ${res.status})`;
    throw new ApiError(res.status, message);
  }

  return res.json() as Promise<T>;
}

export const api = {
  // Public config
  getConfig: () => request<PublicConfig>("/api/config"),

  // Auth
  me: () => request<{ user: User }>("/api/auth/me"),
  login: (email: string, password: string) =>
    request<{ ok: boolean; user: User }>("/api/auth/login", {
      method: "POST",
      body: JSON.stringify({ email, password }),
    }),
  signup: (email: string, password: string, name?: string) =>
    request<{ ok: boolean; user: User }>("/api/auth/signup", {
      method: "POST",
      body: JSON.stringify({ email, password, name: name?.trim() || undefined }),
    }),
  logout: () => request<{ ok: boolean }>("/api/auth/logout", { method: "POST" }),

  // Devices
  listDevices: () => request<Device[]>("/api/devices"),
  createDevice: (name: string) =>
    request<{ claimCode: string; deviceObjectId: string }>("/api/devices", {
      method: "POST",
      body: JSON.stringify({ name }),
    }),
  patchDevice: (
    id: string,
    payload:
      | { name: string }
      | { alarmed: boolean }
      | { clearOverride: true }
      | { overrideAlarmed: boolean; overrideUntil: string }
      | { scheduleRules: ScheduleRule[]; timezoneOffsetMinutes: number }
  ) =>
    request<{ ok: boolean }>(`/api/devices/${id}`, {
      method: "PATCH",
      body: JSON.stringify(payload),
    }),
  deleteDevice: (id: string) =>
    request<{ ok: boolean }>(`/api/devices/${id}`, { method: "DELETE" }),
  rotateWifiCode: (id: string) =>
    request<{ ok: boolean; wifiConfigCode: string }>(`/api/devices/${id}/wifi-code/rotate`, {
      method: "POST",
    }),

  // Sharing
  addShare: (deviceId: string, email: string, role: ShareRole) =>
    request<{ ok: boolean; sharedUser: SharedUser }>(`/api/devices/${deviceId}/shares`, {
      method: "POST",
      body: JSON.stringify({ email, role }),
    }),
  updateShareRole: (deviceId: string, userId: string, role: ShareRole) =>
    request<{ ok: boolean }>(`/api/devices/${deviceId}/shares/${userId}`, {
      method: "PATCH",
      body: JSON.stringify({ role }),
    }),
  removeShare: (deviceId: string, userId: string) =>
    request<{ ok: boolean }>(`/api/devices/${deviceId}/shares/${userId}`, {
      method: "DELETE",
    }),
  leaveDevice: (deviceId: string) =>
    request<{ ok: boolean }>(`/api/devices/${deviceId}/leave`, {
      method: "POST",
    }),

  // Logs
  listLogs: (page: number, pageSize: number) =>
    request<LogsResponse>(`/api/logs?page=${page}&pageSize=${pageSize}`),

  // Push notifications
  subscribePush: (sub: PushSubscriptionJSON) =>
    request<{ ok: boolean }>("/api/push/subscribe", {
      method: "POST",
      body: JSON.stringify(sub),
    }),
  unsubscribePush: (endpoint: string) =>
    request<{ ok: boolean }>("/api/push/subscribe", {
      method: "DELETE",
      body: JSON.stringify({ endpoint }),
    }),
};

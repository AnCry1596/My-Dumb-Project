import { useState, type FormEvent } from "react";
import { api, ApiError, type Device, type ScheduleRule, type ShareRole } from "../lib/api";
import { deriveApSsid } from "../lib/wifiCache";
import WifiQrCode from "./WifiQrCode";

const DAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

export default function DeviceCard({
  device,
  onChanged,
  selected,
  onToggleSelected,
}: {
  device: Device;
  onChanged: () => void;
  selected: boolean;
  onToggleSelected?: () => void;
}) {
  const id = device._id;
  const isOwner = device.role === "owner";
  const canControl = device.role === "owner" || device.role === "controller";

  const [editingName, setEditingName] = useState<string | null>(null);
  const [showSchedule, setShowSchedule] = useState(false);
  const [showSharing, setShowSharing] = useState(false);
  const [overrideMinutes, setOverrideMinutes] = useState(60);
  const [rules, setRules] = useState<ScheduleRule[]>(device.scheduleRules ?? []);
  const [busy, setBusy] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);

  // Sharing form state (owner-only)
  const [shareEmail, setShareEmail] = useState("");
  const [shareRole, setShareRole] = useState<ShareRole>("viewer");
  const [shareBusy, setShareBusy] = useState(false);
  const [shareError, setShareError] = useState<string | null>(null);

  // WiFi verification code state (owner-only)
  const [revealWifiCode, setRevealWifiCode] = useState(false);
  const [showWifiQr, setShowWifiQr] = useState(false);
  const [copiedWifiCode, setCopiedWifiCode] = useState(false);
  const [rotatingWifiCode, setRotatingWifiCode] = useState(false);
  const [wifiCodeError, setWifiCodeError] = useState<string | null>(null);
  const resolvedApSsid = device.apSsid || (device.deviceId ? deriveApSsid(device.deviceId) : "");

  const hasOverride =
    Boolean(device.tempOverrideUntil) && new Date(device.tempOverrideUntil!) > new Date();

  async function runAction(fn: () => Promise<unknown>) {
    setBusy(true);
    setActionError(null);
    try {
      await fn();
      onChanged();
    } catch (err) {
      setActionError(err instanceof ApiError ? err.message : "Action failed");
    } finally {
      setBusy(false);
    }
  }

  function toggleSchedulePanel() {
    if (!showSchedule) {
      setRules(device.scheduleRules ?? []);
    }
    setShowSchedule((s) => !s);
  }

  async function toggleAlarmed() {
    await runAction(() => api.patchDevice(id, { alarmed: !device.alarmed }));
  }

  async function disalarmFor(minutes: number) {
    if (!Number.isFinite(minutes) || minutes < 1) return;
    const until = new Date(Date.now() + minutes * 60_000).toISOString();
    await runAction(() =>
      api.patchDevice(id, { overrideAlarmed: false, overrideUntil: until })
    );
  }

  async function clearOverride() {
    await runAction(() => api.patchDevice(id, { clearOverride: true }));
  }

  async function removeDevice() {
    if (!confirm(`Remove "${device.name}"? This can't be undone.`)) return;
    await runAction(() => api.deleteDevice(id));
  }

  async function leaveSharedDevice() {
    if (!confirm(`Leave shared device "${device.name}"? You will lose access to its logs and alerts.`)) {
      return;
    }
    await runAction(() => api.leaveDevice(id));
  }

  async function saveSchedule() {
    await runAction(() =>
      api.patchDevice(id, {
        scheduleRules: rules,
        timezoneOffsetMinutes: -new Date().getTimezoneOffset(),
      })
    );
  }

  function addRule() {
    setRules([...rules, { day: 1, start: "09:00", end: "17:00" }]);
  }

  function updateRule(i: number, patch: Partial<ScheduleRule>) {
    setRules(rules.map((r, idx) => (idx === i ? { ...r, ...patch } : r)));
  }

  function removeRule(i: number) {
    setRules(rules.filter((_, idx) => idx !== i));
  }

  async function handleAddShare(e: FormEvent) {
    e.preventDefault();
    if (!shareEmail.trim()) return;
    setShareBusy(true);
    setShareError(null);
    try {
      await api.addShare(id, shareEmail.trim(), shareRole);
      setShareEmail("");
      onChanged();
    } catch (err) {
      setShareError(err instanceof ApiError ? err.message : "Failed to share device");
    } finally {
      setShareBusy(false);
    }
  }

  async function handleRoleChange(userId: string, role: ShareRole) {
    setShareBusy(true);
    setShareError(null);
    try {
      await api.updateShareRole(id, userId, role);
      onChanged();
    } catch (err) {
      setShareError(err instanceof ApiError ? err.message : "Failed to update role");
    } finally {
      setShareBusy(false);
    }
  }

  async function handleRevokeShare(userId: string, email: string) {
    if (!confirm(`Revoke ${email}'s access to "${device.name}"?`)) return;
    setShareBusy(true);
    setShareError(null);
    try {
      await api.removeShare(id, userId);
      onChanged();
    } catch (err) {
      setShareError(err instanceof ApiError ? err.message : "Failed to revoke access");
    } finally {
      setShareBusy(false);
    }
  }

  async function handleCopyWifiCode() {
    if (!device.wifiConfigCode) return;
    try {
      await navigator.clipboard.writeText(device.wifiConfigCode);
      setCopiedWifiCode(true);
      window.setTimeout(() => setCopiedWifiCode(false), 2000);
    } catch {
      setWifiCodeError("Clipboard unavailable — reveal and copy manually.");
    }
  }

  async function handleRotateWifiCode() {
    if (
      !confirm(
        `Generate a new WiFi verification code for "${device.name}"? The ESP32 will update immediately and the previous code will stop working.`
      )
    ) {
      return;
    }
    setRotatingWifiCode(true);
    setWifiCodeError(null);
    try {
      await api.rotateWifiCode(id);
      setRevealWifiCode(true);
      onChanged();
    } catch (err) {
      setWifiCodeError(err instanceof ApiError ? err.message : "Failed to rotate WiFi code");
    } finally {
      setRotatingWifiCode(false);
    }
  }

  const roleBadge =
    device.role === "owner" ? (
      <span className="rounded-full bg-zinc-100 px-2 py-0.5 text-[11px] font-medium text-zinc-700 dark:bg-zinc-800 dark:text-zinc-300">
        Owner
      </span>
    ) : device.role === "controller" ? (
      <span className="rounded-full bg-blue-100 px-2 py-0.5 text-[11px] font-medium text-blue-700 dark:bg-blue-950 dark:text-blue-300">
        Shared · Controller
      </span>
    ) : (
      <span className="rounded-full bg-zinc-100 px-2 py-0.5 text-[11px] font-medium text-zinc-600 dark:bg-zinc-800 dark:text-zinc-400">
        Shared · Viewer
      </span>
    );

  return (
    <li className="flex flex-col gap-3 rounded-lg border border-zinc-200 bg-white px-4 py-3 text-sm dark:border-zinc-800 dark:bg-zinc-900">
      <div className="flex items-center justify-between gap-3">
        {editingName !== null && isOwner ? (
          <div className="flex flex-1 gap-2">
            <input
              value={editingName}
              onChange={(e) => setEditingName(e.target.value)}
              className="flex-1 rounded border border-zinc-300 px-2 py-1 text-sm dark:border-zinc-700 dark:bg-zinc-950"
            />
            <button
              onClick={async () => {
                if (!editingName.trim()) return;
                await runAction(() => api.patchDevice(id, { name: editingName.trim() }));
                setEditingName(null);
              }}
              disabled={busy}
              className="text-sm underline cursor-pointer"
            >
              Save
            </button>
            <button
              onClick={() => setEditingName(null)}
              className="text-sm text-zinc-500 cursor-pointer"
            >
              Cancel
            </button>
          </div>
        ) : (
          <>
            <div className="flex items-center gap-3 min-w-0">
              {isOwner && onToggleSelected && (
                <input
                  type="checkbox"
                  checked={selected}
                  onChange={onToggleSelected}
                  aria-label={`Select ${device.name}`}
                  className="h-4 w-4 shrink-0"
                />
              )}
              <div className="flex flex-col min-w-0">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="font-medium text-black dark:text-zinc-50 truncate">
                    {device.name}
                  </span>
                  {roleBadge}
                </div>
                <span className="flex flex-wrap items-center gap-1.5 text-xs text-zinc-500 dark:text-zinc-400 mt-0.5">
                  {device.deviceId ? (
                    <>
                      <span
                        className={`inline-block h-1.5 w-1.5 rounded-full ${
                          device.online ? "bg-green-500" : "bg-zinc-400"
                        }`}
                      />
                      <span>
                        {device.deviceId} · {device.online ? "Online (WS)" : "Offline"}
                      </span>
                    </>
                  ) : (
                    <span>
                      Waiting for device to pair...
                      {isOwner && device.claimCode && (
                        <>
                          {" "}
                          Code: <strong className="font-mono text-black dark:text-zinc-100">{device.claimCode}</strong>
                        </>
                      )}
                    </span>
                  )}
                  {!isOwner && (device.ownerName || device.ownerEmail) && (
                    <span>
                      · Owner: {device.ownerName ? `${device.ownerName} (${device.ownerEmail})` : device.ownerEmail}
                    </span>
                  )}
                </span>
              </div>
            </div>

            <div className="flex shrink-0 gap-3">
              {isOwner ? (
                <>
                  <button
                    onClick={() => setEditingName(device.name)}
                    className="text-sm underline cursor-pointer"
                  >
                    Rename
                  </button>
                  <button
                    onClick={removeDevice}
                    disabled={busy}
                    className="text-sm text-red-600 underline disabled:opacity-50 dark:text-red-400 cursor-pointer"
                  >
                    Remove
                  </button>
                </>
              ) : (
                <button
                  onClick={leaveSharedDevice}
                  disabled={busy}
                  className="text-sm text-red-600 underline disabled:opacity-50 dark:text-red-400 cursor-pointer"
                >
                  Leave
                </button>
              )}
            </div>
          </>
        )}
      </div>

      {actionError && (
        <p className="text-xs text-red-600 dark:text-red-400">{actionError}</p>
      )}

      {device.deviceId && (
        <>
          <div className="flex items-center justify-between border-t border-zinc-100 pt-3 dark:border-zinc-800">
            <div className="flex items-center gap-2">
              <span
                className={`inline-block h-2 w-2 rounded-full ${
                  device.currentlyAlarmed ? "bg-red-500" : "bg-zinc-400"
                }`}
              />
              <span className="text-xs text-zinc-500 dark:text-zinc-400">
                {device.currentlyAlarmed ? "Alarmed" : "Disalarmed"}
                {hasOverride &&
                  ` until ${new Date(device.tempOverrideUntil!).toLocaleTimeString()}`}
              </span>
            </div>

            {canControl ? (
              <button
                onClick={toggleAlarmed}
                disabled={busy}
                className="rounded bg-black px-3 py-1.5 text-xs font-medium text-white disabled:opacity-50 dark:bg-white dark:text-black cursor-pointer"
              >
                {device.alarmed ? "Disalarm" : "Alarm"} (base state)
              </button>
            ) : (
              <span className="text-xs text-zinc-400 dark:text-zinc-500">View-only</span>
            )}
          </div>

          {canControl && (
            <div className="flex flex-wrap items-center gap-2 text-xs">
              <span className="text-zinc-500 dark:text-zinc-400">Quick disalarm:</span>
              {[30, 60, 240].map((m) => (
                <button
                  key={m}
                  onClick={() => disalarmFor(m)}
                  disabled={busy}
                  className="rounded border border-zinc-300 px-2 py-1 disabled:opacity-50 dark:border-zinc-700 cursor-pointer"
                >
                  {m < 60 ? `${m}m` : `${m / 60}h`}
                </button>
              ))}
              <input
                type="number"
                min={1}
                value={overrideMinutes}
                onChange={(e) => setOverrideMinutes(Number(e.target.value))}
                className="w-16 rounded border border-zinc-300 px-1 py-1 dark:border-zinc-700 dark:bg-zinc-950"
              />
              <button
                onClick={() => disalarmFor(overrideMinutes)}
                disabled={busy}
                className="rounded border border-zinc-300 px-2 py-1 disabled:opacity-50 dark:border-zinc-700 cursor-pointer"
              >
                min
              </button>
              {hasOverride && (
                <button
                  onClick={clearOverride}
                  disabled={busy}
                  className="underline cursor-pointer"
                >
                  Clear override
                </button>
              )}
            </div>
          )}
        </>
      )}

      {/* Owner-only WiFi Verification Code & WPA2 AP QR */}
      {isOwner && device.deviceId && (
        <div className="flex flex-col gap-1.5 rounded-md border border-zinc-200 bg-zinc-50 px-3 py-2 text-xs dark:border-zinc-800 dark:bg-zinc-950">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex flex-wrap items-center gap-2">
              <span className="font-medium text-zinc-700 dark:text-zinc-300">
                WiFi code:
              </span>
              {device.wifiConfigCode ? (
                <code className="rounded bg-white px-2 py-0.5 font-mono text-xs font-bold tracking-wider text-black border border-zinc-200 dark:bg-zinc-900 dark:text-zinc-100 dark:border-zinc-700">
                  {revealWifiCode ? device.wifiConfigCode : "••••-••••"}
                </code>
              ) : (
                <span className="text-zinc-500 dark:text-zinc-400">
                  Pending sync (reconnect device with updated firmware)
                </span>
              )}
              {resolvedApSsid && (
                <span className="text-[11px] text-zinc-500 dark:text-zinc-400">
                  AP: <code className="font-mono text-zinc-700 dark:text-zinc-300">{resolvedApSsid}</code>
                </span>
              )}
            </div>

            {device.wifiConfigCode && (
              <div className="flex items-center gap-2.5">
                <button
                  type="button"
                  onClick={() => setRevealWifiCode((v) => !v)}
                  className="underline text-zinc-600 hover:text-black dark:text-zinc-400 dark:hover:text-zinc-100 cursor-pointer"
                >
                  {revealWifiCode ? "Hide" : "Show"}
                </button>
                <button
                  type="button"
                  onClick={handleCopyWifiCode}
                  className="underline text-zinc-600 hover:text-black dark:text-zinc-400 dark:hover:text-zinc-100 cursor-pointer"
                >
                  {copiedWifiCode ? "Copied" : "Copy"}
                </button>
                <button
                  type="button"
                  onClick={() => setShowWifiQr((v) => !v)}
                  className="underline text-zinc-600 hover:text-black dark:text-zinc-400 dark:hover:text-zinc-100 cursor-pointer"
                >
                  {showWifiQr ? "Hide QR" : "QR"}
                </button>
                <button
                  type="button"
                  onClick={handleRotateWifiCode}
                  disabled={!device.online || rotatingWifiCode}
                  title={
                    device.online
                      ? "Generate a new WiFi verification code and sync it to this ESP32"
                      : "Device must be online to rotate its WiFi verification code"
                  }
                  className="underline text-zinc-600 hover:text-black disabled:opacity-40 disabled:cursor-not-allowed dark:text-zinc-400 dark:hover:text-zinc-100 cursor-pointer"
                >
                  {rotatingWifiCode ? "Rotating..." : "Rotate"}
                </button>
              </div>
            )}
          </div>
          <p className="text-[11px] text-zinc-500 dark:text-zinc-400">
            WPA2 password &amp; portal code for &quot;{resolvedApSsid}&quot; (cached offline in this
            browser when your old WiFi dies).
          </p>
          {showWifiQr && device.wifiConfigCode && resolvedApSsid && (
            <WifiQrCode apSsid={resolvedApSsid} password={device.wifiConfigCode} />
          )}
          {wifiCodeError && (
            <p className="text-[11px] text-red-600 dark:text-red-400">{wifiCodeError}</p>
          )}
        </div>
      )}

      {/* Footer toggles: Weekly Schedule + Sharing Access */}
      <div className="flex flex-wrap items-center gap-4 pt-1">
        {device.deviceId && (isOwner || device.scheduleRules.length > 0) && (
          <button
            onClick={toggleSchedulePanel}
            className="text-xs underline text-zinc-500 hover:text-black dark:text-zinc-400 dark:hover:text-zinc-200 cursor-pointer"
          >
            {showSchedule
              ? "Hide weekly schedule"
              : isOwner
                ? `Edit weekly schedule (${device.scheduleRules.length} rule${device.scheduleRules.length === 1 ? "" : "s"})`
                : `View weekly schedule (${device.scheduleRules.length} rule${device.scheduleRules.length === 1 ? "" : "s"})`}
          </button>
        )}

        {isOwner && (
          <button
            onClick={() => setShowSharing((s) => !s)}
            className="text-xs underline text-zinc-500 hover:text-black dark:text-zinc-400 dark:hover:text-zinc-200 cursor-pointer"
          >
            {showSharing
              ? "Hide sharing"
              : `Manage shared users (${device.sharedWith.length})`}
          </button>
        )}
      </div>

      {/* Weekly Schedule Editor / Read-Only Viewer */}
      {showSchedule && device.deviceId && (
        <div className="flex flex-col gap-2 border-t border-zinc-100 pt-3 dark:border-zinc-800">
          <p className="text-xs text-zinc-500 dark:text-zinc-400">
            {isOwner
              ? "Device disalarms automatically during these recurring windows (your local time)."
              : "Recurring weekly windows when this device disalarms automatically (owner's configured timezone)."}
          </p>

          {isOwner ? (
            <>
              {rules.map((rule, i) => (
                <div key={i} className="flex items-center gap-2 text-xs">
                  <select
                    value={rule.day}
                    onChange={(e) => updateRule(i, { day: Number(e.target.value) })}
                    className="rounded border border-zinc-300 px-1 py-1 dark:border-zinc-700 dark:bg-zinc-950"
                  >
                    {DAYS.map((d, idx) => (
                      <option key={idx} value={idx}>
                        {d}
                      </option>
                    ))}
                  </select>
                  <input
                    type="time"
                    value={rule.start}
                    onChange={(e) => updateRule(i, { start: e.target.value })}
                    className="rounded border border-zinc-300 px-1 py-1 dark:border-zinc-700 dark:bg-zinc-950"
                  />
                  <span>to</span>
                  <input
                    type="time"
                    value={rule.end}
                    onChange={(e) => updateRule(i, { end: e.target.value })}
                    className="rounded border border-zinc-300 px-1 py-1 dark:border-zinc-700 dark:bg-zinc-950"
                  />
                  <button
                    onClick={() => removeRule(i)}
                    className="text-red-600 dark:text-red-400 cursor-pointer"
                  >
                    Remove
                  </button>
                </div>
              ))}
              <div className="flex gap-2">
                <button onClick={addRule} className="text-xs underline cursor-pointer">
                  + Add window
                </button>
                <button
                  onClick={saveSchedule}
                  disabled={busy}
                  className="rounded bg-black px-3 py-1 text-xs font-medium text-white disabled:opacity-50 dark:bg-white dark:text-black cursor-pointer"
                >
                  Save schedule
                </button>
              </div>
            </>
          ) : (
            <ul className="flex flex-col gap-1 text-xs text-zinc-600 dark:text-zinc-300">
              {device.scheduleRules.map((rule, i) => (
                <li key={i}>
                  {DAYS[rule.day] ?? rule.day}: {rule.start} – {rule.end}
                </li>
              ))}
            </ul>
          )}
        </div>
      )}

      {/* Owner Sharing Management Panel */}
      {showSharing && isOwner && (
        <div className="flex flex-col gap-3 border-t border-zinc-100 pt-3 dark:border-zinc-800">
          <div>
            <p className="text-xs font-medium text-black dark:text-zinc-100">Shared access</p>
            <p className="text-xs text-zinc-500 dark:text-zinc-400">
              Viewers see logs, status, and alerts. Controllers can also alarm/disalarm this device.
            </p>
          </div>

          <form onSubmit={handleAddShare} className="flex flex-wrap gap-2 text-xs">
            <input
              type="email"
              required
              placeholder="User email to share with"
              value={shareEmail}
              onChange={(e) => setShareEmail(e.target.value)}
              className="flex-1 min-w-[180px] rounded border border-zinc-300 px-2.5 py-1.5 dark:border-zinc-700 dark:bg-zinc-950"
            />
            <select
              value={shareRole}
              onChange={(e) => setShareRole(e.target.value as ShareRole)}
              aria-label="Shared user role"
              className="rounded border border-zinc-300 px-2 py-1.5 dark:border-zinc-700 dark:bg-zinc-950"
            >
              <option value="viewer">Viewer</option>
              <option value="controller">Controller</option>
            </select>
            <button
              type="submit"
              disabled={shareBusy}
              className="rounded bg-black px-3 py-1.5 font-medium text-white disabled:opacity-50 dark:bg-white dark:text-black cursor-pointer"
            >
              {shareBusy ? "Sharing..." : "Share"}
            </button>
          </form>

          {shareError && (
            <p className="text-xs text-red-600 dark:text-red-400">{shareError}</p>
          )}

          {device.sharedWith.length === 0 ? (
            <p className="text-xs text-zinc-500 dark:text-zinc-400">
              Not shared with anyone yet.
            </p>
          ) : (
            <ul className="flex flex-col gap-2">
              {device.sharedWith.map((su) => (
                <li
                  key={su.userId}
                  className="flex items-center justify-between gap-2 rounded border border-zinc-100 bg-zinc-50 px-3 py-2 text-xs dark:border-zinc-800 dark:bg-zinc-950"
                >
                  <div className="flex flex-col min-w-0">
                    <span className="font-medium text-black dark:text-zinc-100 truncate">
                      {su.name ? `${su.name} (${su.email})` : su.email}
                    </span>
                    <span className="text-[11px] text-zinc-500 dark:text-zinc-400">
                      Added {new Date(su.addedAt).toLocaleDateString()}
                    </span>
                  </div>
                  <div className="flex items-center gap-2 shrink-0">
                    <select
                      value={su.role}
                      disabled={shareBusy}
                      onChange={(e) => handleRoleChange(su.userId, e.target.value as ShareRole)}
                      aria-label={`Role for ${su.email}`}
                      className="rounded border border-zinc-300 px-1.5 py-1 dark:border-zinc-700 dark:bg-zinc-900"
                    >
                      <option value="viewer">Viewer</option>
                      <option value="controller">Controller</option>
                    </select>
                    <button
                      onClick={() => handleRevokeShare(su.userId, su.email)}
                      disabled={shareBusy}
                      className="text-red-600 underline disabled:opacity-50 dark:text-red-400 cursor-pointer"
                    >
                      Revoke
                    </button>
                  </div>
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
    </li>
  );
}

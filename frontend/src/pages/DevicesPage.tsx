import { useCallback, useEffect, useState, type FormEvent } from "react";
import DeviceCard from "../components/DeviceCard";
import WifiQrCode from "../components/WifiQrCode";
import { api, ApiError, type Device } from "../lib/api";
import {
  loadOwnedWifiCache,
  saveOwnedWifiCache,
  type CachedWifiCode,
} from "../lib/wifiCache";

export default function DevicesPage() {
  const [devices, setDevices] = useState<Device[] | null>(null);
  const [cachedWifi, setCachedWifi] = useState<CachedWifiCode[]>(() => loadOwnedWifiCache());
  const [revealedOfflineIds, setRevealedOfflineIds] = useState<Set<string>>(new Set());
  const [qrOfflineId, setQrOfflineId] = useState<string | null>(null);
  const [copiedOfflineId, setCopiedOfflineId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [newName, setNewName] = useState("");
  const [pendingCode, setPendingCode] = useState<string | null>(null);
  const [pendingDeviceObjectId, setPendingDeviceObjectId] = useState<string | null>(null);
  const [selectedIds, setSelectedIds] = useState<Set<string>>(new Set());
  const [removing, setRemoving] = useState(false);

  const load = useCallback(async () => {
    try {
      const data = await api.listDevices();
      setDevices(data);
      setCachedWifi(saveOwnedWifiCache(data));
      setError(null);
    } catch (e) {
      setError((e as Error).message);
    }
  }, []);

  useEffect(() => {
    void load();
    const id = window.setInterval(load, 3000);
    return () => window.clearInterval(id);
  }, [load]);

  const stillPending =
    pendingDeviceObjectId !== null &&
    !devices?.find((d) => d._id === pendingDeviceObjectId)?.deviceId;

  async function handleAdd(e: FormEvent) {
    e.preventDefault();
    try {
      const { claimCode, deviceObjectId } = await api.createDevice(newName.trim() || "New device");
      setPendingCode(claimCode);
      setPendingDeviceObjectId(deviceObjectId);
      setNewName("");
      setError(null);
      void load();
    } catch (err) {
      setError(err instanceof ApiError ? err.message : "Failed to create device");
    }
  }

  function toggleSelected(id: string) {
    setSelectedIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }

  async function removeSelected() {
    if (
      !confirm(
        `Remove ${selectedIds.size} device${selectedIds.size === 1 ? "" : "s"}? This can't be undone.`
      )
    ) {
      return;
    }
    setRemoving(true);
    await Promise.all([...selectedIds].map((id) => api.deleteDevice(id).catch(() => undefined)));
    setSelectedIds(new Set());
    setRemoving(false);
    void load();
  }

  const ownedDevices = devices?.filter((d) => d.role === "owner") ?? [];
  const sharedDevices = devices?.filter((d) => d.role !== "owner") ?? [];

  return (
    <div className="flex flex-col flex-1 items-center bg-zinc-50 dark:bg-black">
      <main className="flex flex-1 w-full max-w-3xl flex-col py-12 px-6">
        <h1 className="text-2xl font-semibold text-black dark:text-zinc-50 mb-1">Devices</h1>
        <p className="text-sm text-zinc-500 dark:text-zinc-400 mb-6">
          Add a device, enter the pairing code on its WiFi setup page, or share your devices with
          other accounts.
        </p>

        <form onSubmit={handleAdd} className="flex gap-2 mb-4">
          <input
            type="text"
            placeholder="Device name (e.g. Front Door)"
            value={newName}
            onChange={(e) => setNewName(e.target.value)}
            className="flex-1 rounded border border-zinc-300 bg-white px-3 py-2 text-sm dark:border-zinc-700 dark:bg-zinc-950"
          />
          <button
            type="submit"
            className="rounded bg-black px-4 py-2 text-sm font-medium text-white dark:bg-white dark:text-black cursor-pointer"
          >
            Add device
          </button>
        </form>

        {pendingCode && stillPending && (
          <div className="mb-6 rounded-lg border border-blue-300 bg-blue-50 px-4 py-3 text-sm dark:border-blue-900 dark:bg-blue-950">
            Pairing code: <span className="font-mono text-lg font-bold">{pendingCode}</span>
            <p className="mt-1 text-xs text-zinc-500 dark:text-zinc-400">
              Connect to the device&apos;s &quot;SmartDoor-XXXX&quot; WiFi network (shown on its
              LCD), open the setup page, enter your home WiFi and this code. Once paired, the AP
              locks with WPA2 and its verification code + QR appear on this device&apos;s card.
            </p>
          </div>
        )}

        {error && <p className="text-sm text-red-600 dark:text-red-400 mb-4">{error}</p>}

        {error && cachedWifi.length > 0 && (
          <section className="mb-6 rounded-lg border border-amber-300 bg-amber-50 p-4 text-xs dark:border-amber-900 dark:bg-amber-950/60">
            <h2 className="font-semibold text-amber-900 dark:text-amber-200 mb-1">
              Offline WiFi Recovery Codes (cached locally)
            </h2>
            <p className="text-amber-800 dark:text-amber-300/90 mb-3">
              Server unreachable — use these cached WPA2 passwords &amp; portal codes to reconnect
              your ESP32 boards via their SmartDoor APs.
            </p>
            <ul className="flex flex-col gap-2">
              {cachedWifi.map((entry) => {
                const revealed = revealedOfflineIds.has(entry.id);
                return (
                  <li
                    key={entry.id}
                    className="flex flex-col gap-1.5 rounded border border-amber-200 bg-white px-3 py-2 dark:border-amber-900 dark:bg-zinc-900"
                  >
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="font-medium text-black dark:text-zinc-100">
                          {entry.name}
                        </span>
                        <span className="text-zinc-500 dark:text-zinc-400">
                          AP: <code className="font-mono">{entry.apSsid}</code>
                        </span>
                        <code className="rounded border border-zinc-200 bg-zinc-50 px-2 py-0.5 font-mono font-bold dark:border-zinc-700 dark:bg-zinc-950">
                          {revealed ? entry.wifiConfigCode : "••••-••••"}
                        </code>
                      </div>
                      <div className="flex items-center gap-2.5">
                        <button
                          type="button"
                          onClick={() =>
                            setRevealedOfflineIds((prev) => {
                              const next = new Set(prev);
                              if (next.has(entry.id)) next.delete(entry.id);
                              else next.add(entry.id);
                              return next;
                            })
                          }
                          className="underline cursor-pointer"
                        >
                          {revealed ? "Hide" : "Show"}
                        </button>
                        <button
                          type="button"
                          onClick={() => {
                            void navigator.clipboard
                              ?.writeText(entry.wifiConfigCode)
                              .then(() => {
                                setCopiedOfflineId(entry.id);
                                window.setTimeout(() => setCopiedOfflineId(null), 2000);
                              })
                              .catch(() => undefined);
                          }}
                          className="underline cursor-pointer"
                        >
                          {copiedOfflineId === entry.id ? "Copied" : "Copy"}
                        </button>
                        <button
                          type="button"
                          onClick={() =>
                            setQrOfflineId((curr) => (curr === entry.id ? null : entry.id))
                          }
                          className="underline cursor-pointer"
                        >
                          {qrOfflineId === entry.id ? "Hide QR" : "QR"}
                        </button>
                      </div>
                    </div>
                    {qrOfflineId === entry.id && (
                      <WifiQrCode apSsid={entry.apSsid} password={entry.wifiConfigCode} />
                    )}
                  </li>
                );
              })}
            </ul>
          </section>
        )}
        {devices === null && !error && <p className="text-sm text-zinc-500">Loading...</p>}
        {devices !== null && devices.length === 0 && (
          <p className="text-sm text-zinc-500">No devices yet.</p>
        )}

        {ownedDevices.length > 0 && (
          <section className="mb-8">
            <div className="flex items-center justify-between mb-3">
              <h2 className="text-xs font-semibold uppercase tracking-wider text-zinc-500 dark:text-zinc-400">
                My Devices ({ownedDevices.length})
              </h2>
              {selectedIds.size > 0 && (
                <button
                  onClick={removeSelected}
                  disabled={removing}
                  className="rounded border border-red-300 px-3 py-1 text-xs font-medium text-red-600 disabled:opacity-50 dark:border-red-900 dark:text-red-400 cursor-pointer"
                >
                  Remove {selectedIds.size} selected
                </button>
              )}
            </div>
            <ul className="flex flex-col gap-2">
              {ownedDevices.map((d) => (
                <DeviceCard
                  key={d._id}
                  device={d}
                  onChanged={load}
                  selected={selectedIds.has(d._id)}
                  onToggleSelected={() => toggleSelected(d._id)}
                />
              ))}
            </ul>
          </section>
        )}

        {sharedDevices.length > 0 && (
          <section>
            <h2 className="text-xs font-semibold uppercase tracking-wider text-zinc-500 dark:text-zinc-400 mb-3">
              Shared with me ({sharedDevices.length})
            </h2>
            <ul className="flex flex-col gap-2">
              {sharedDevices.map((d) => (
                <DeviceCard key={d._id} device={d} onChanged={load} selected={false} />
              ))}
            </ul>
          </section>
        )}
      </main>
    </div>
  );
}

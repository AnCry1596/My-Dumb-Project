import { useCallback, useEffect, useState, type FormEvent } from "react";
import DeviceCard from "../components/DeviceCard";
import { api, ApiError, type Device } from "../lib/api";

export default function DevicesPage() {
  const [devices, setDevices] = useState<Device[] | null>(null);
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
              Connect to the device&apos;s &quot;SmartDoor-Setup&quot; WiFi network, open the setup
              page, enter your home WiFi and this code.
            </p>
          </div>
        )}

        {error && <p className="text-sm text-red-600 dark:text-red-400 mb-4">{error}</p>}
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

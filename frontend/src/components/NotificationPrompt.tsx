import { useEffect, useState } from "react";
import { api } from "../lib/api";

function urlBase64ToUint8Array(base64String: string) {
  const padding = "=".repeat((4 - (base64String.length % 4)) % 4);
  const base64 = (base64String + padding).replace(/-/g, "+").replace(/_/g, "/");
  const raw = atob(base64);
  return Uint8Array.from([...raw].map((c) => c.charCodeAt(0)));
}

export default function NotificationPrompt() {
  const [status, setStatus] = useState<"loading" | "unsupported" | "denied" | "subscribed" | "available">(
    "loading"
  );
  const [vapidPublicKey, setVapidPublicKey] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let cancelled = false;

    async function check() {
      if (!("serviceWorker" in navigator) || !("PushManager" in window)) {
        if (!cancelled) setStatus("unsupported");
        return;
      }

      const config = await api.getConfig().catch(() => ({ vapidPublicKey: null }));
      const key = config.vapidPublicKey || import.meta.env.VITE_VAPID_PUBLIC_KEY || null;
      if (!key) {
        if (!cancelled) setStatus("unsupported");
        return;
      }
      if (!cancelled) setVapidPublicKey(key);

      if (Notification.permission === "denied") {
        if (!cancelled) setStatus("denied");
        return;
      }

      const existingReg = await navigator.serviceWorker.getRegistration();
      if (existingReg) {
        const sub = await existingReg.pushManager.getSubscription();
        if (sub) {
          if (!cancelled) setStatus("subscribed");
          return;
        }
      }

      if (!cancelled) setStatus("available");
    }

    void check();
    return () => {
      cancelled = true;
    };
  }, []);

  async function subscribe() {
    if (!vapidPublicKey) {
      setStatus("unsupported");
      return;
    }

    setBusy(true);
    try {
      const permission = await Notification.requestPermission();
      if (permission !== "granted") {
        setStatus("denied");
        return;
      }

      const reg = await navigator.serviceWorker.register("/sw.js");
      await navigator.serviceWorker.ready;
      const sub = await reg.pushManager.subscribe({
        userVisibleOnly: true,
        applicationServerKey: urlBase64ToUint8Array(vapidPublicKey),
      });

      await api.subscribePush(sub.toJSON());
      setStatus("subscribed");
    } finally {
      setBusy(false);
    }
  }

  if (status === "loading" || status === "subscribed" || status === "unsupported") return null;

  return (
    <div className="mb-6 flex items-center justify-between gap-4 rounded-lg border border-amber-300 bg-amber-50 px-4 py-3 text-sm dark:border-amber-900 dark:bg-amber-950">
      <span>
        {status === "denied"
          ? "Notifications are blocked in your browser settings — enable them to get alarm and offline alerts."
          : "Turn on notifications to get alerted when a door opens while alarmed or goes offline (for owned and shared devices)."}
      </span>
      {status === "available" && (
        <button
          onClick={subscribe}
          disabled={busy}
          className="shrink-0 rounded bg-black px-3 py-1.5 text-xs font-medium text-white disabled:opacity-50 dark:bg-white dark:text-black cursor-pointer"
        >
          {busy ? "Enabling..." : "Enable"}
        </button>
      )}
    </div>
  );
}

import { useEffect, useState } from "react";
import QRCode from "qrcode";
import { buildWifiQrPayload } from "../lib/wifiCache";

export default function WifiQrCode({
  apSsid,
  password,
}: {
  apSsid: string;
  password: string;
}) {
  const [dataUrl, setDataUrl] = useState<string | null>(null);
  const [error, setError] = useState(false);

  useEffect(() => {
    let cancelled = false;
    const payload = buildWifiQrPayload(apSsid, password);
    QRCode.toDataURL(payload, {
      width: 180,
      margin: 2,
      errorCorrectionLevel: "M",
      color: { dark: "#000000", light: "#ffffff" },
    })
      .then((url) => {
        if (!cancelled) {
          setDataUrl(url);
          setError(false);
        }
      })
      .catch(() => {
        if (!cancelled) setError(true);
      });
    return () => {
      cancelled = true;
    };
  }, [apSsid, password]);

  if (error) {
    return <p className="text-[11px] text-red-600 dark:text-red-400">Could not generate QR code.</p>;
  }

  return (
    <div className="mt-1.5 flex flex-col items-center gap-1.5 rounded border border-zinc-200 bg-white p-3 dark:border-zinc-700 dark:bg-zinc-900">
      {dataUrl ? (
        <img
          src={dataUrl}
          alt={`WiFi QR code for ${apSsid}`}
          width={180}
          height={180}
          className="rounded bg-white"
        />
      ) : (
        <div className="h-[180px] w-[180px] animate-pulse rounded bg-zinc-100 dark:bg-zinc-800" />
      )}
      <p className="text-center text-[11px] text-zinc-600 dark:text-zinc-300">
        Scan with phone camera to join <code className="font-mono font-semibold">{apSsid}</code>{" "}
        (WPA2), then open <code className="font-mono">http://192.168.4.1</code>.
      </p>
    </div>
  );
}

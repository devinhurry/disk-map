import type { Locale } from "../i18n";

export function formatBytes(bytes: number | null | undefined, decimals = 2): string {
  if (typeof bytes !== "number" || !Number.isFinite(bytes)) return "—";
  if (bytes === 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = Math.abs(bytes);
  let idx = 0;
  while (value >= 1000 && idx < units.length - 1) {
    value /= 1000;
    idx += 1;
  }
  if (idx === 0) return `${bytes < 0 ? "−" : ""}${Math.round(value)} B`;
  const formatted = Number(value.toFixed(decimals)).toString();
  return `${bytes < 0 ? "−" : ""}${formatted} ${units[idx]}`;
}

export function formatPercent(part: number, total: number): string {
  if (!total || total <= 0) return "0.0%";
  const pct = (part / total) * 100;
  return `${pct.toFixed(1)}%`;
}

export function formatDuration(ms: number): string {
  if (ms < 1000) return `${ms} ms`;
  return `${(ms / 1000).toFixed(2)} s`;
}

export function formatTimestamp(unixSecs: number): string {
  if (!unixSecs) return "-";
  const d = new Date(unixSecs * 1000);
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, "0");
  const day = String(d.getDate()).padStart(2, "0");
  const hh = String(d.getHours()).padStart(2, "0");
  const mm = String(d.getMinutes()).padStart(2, "0");
  return `${y}-${m}-${day} ${hh}:${mm}`;
}

export function formatCount(n: number, locale: Locale = "en"): string {
  return n.toLocaleString(locale);
}

export function formatItemBytes(item: { allocated_bytes: number; complete: boolean }): string {
  return !item.complete && item.allocated_bytes === 0 ? "—" : formatBytes(item.allocated_bytes);
}

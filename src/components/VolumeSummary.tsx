import type { VolumeSummary as VolumeSummaryData } from "../types";
import { formatBytes, formatPercent } from "../utils/format";

interface VolumeSummaryProps {
  volume: VolumeSummaryData;
}

interface Segment {
  key: string;
  label: string;
  bytes: number;
  color: string;
}

export function VolumeSummary({ volume }: VolumeSummaryProps) {
  const total = Math.max(volume.total_bytes, 1);
  const segments: Segment[] = [
    { key: "scanned", label: "已扫描目录", bytes: volume.scanned_bytes, color: "#90A58B" },
    { key: "unlocated", label: "未定位", bytes: volume.unlocated_bytes, color: "#B8B4AC" },
    { key: "system_other", label: "系统及其他", bytes: volume.system_and_other_bytes, color: "#CF9E85" },
    { key: "reserved", label: "系统保留", bytes: volume.system_reserved_bytes, color: "#CCB686" },
    { key: "available", label: "可用", bytes: volume.available_bytes, color: "#96AEBF" },
  ];

  const size = 148;
  const stroke = 20;
  const radius = (size - stroke) / 2;
  const circumference = 2 * Math.PI * radius;

  let offset = 0;
  const arcs = segments.map((seg) => {
    const ratio = Math.max(0, seg.bytes) / total;
    const len = ratio * circumference;
    const dashOffset = -offset;
    offset += len;
    return { ...seg, len, dashOffset };
  });

  return (
    <section className="volume-summary" aria-label="磁盘容量概览">
      <div className="donut-wrap">
        <svg width={size} height={size} viewBox={`0 0 ${size} ${size}`} className="donut-svg">
          <circle
            cx={size / 2}
            cy={size / 2}
            r={radius}
            fill="none"
            stroke="#EDE9E0"
            strokeWidth={stroke}
          />
          {arcs.map(
            (arc) =>
              arc.len > 0.5 && (
                <circle
                  key={arc.key}
                  cx={size / 2}
                  cy={size / 2}
                  r={radius}
                  fill="none"
                  stroke={arc.color}
                  strokeWidth={stroke}
                  strokeDasharray={`${arc.len} ${circumference}`}
                  strokeDashoffset={arc.dashOffset}
                  transform={`rotate(-90 ${size / 2} ${size / 2})`}
                />
              ),
          )}
        </svg>
        <div className="donut-center">
          <span className="donut-label">总容量</span>
          <span className="donut-total">{formatBytes(volume.total_bytes)}</span>
        </div>
      </div>

      <div className="volume-legend">
        {segments.map((seg) => (
          <div className="legend-row" key={seg.key}>
            <span className="legend-swatch" style={{ backgroundColor: seg.color }} />
            <span className="legend-name">{seg.label}</span>
            <span className="legend-bytes">{formatBytes(seg.bytes)}</span>
            <span className="legend-pct">{formatPercent(seg.bytes, total)}</span>
          </div>
        ))}
      </div>
    </section>
  );
}

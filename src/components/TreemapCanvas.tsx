import { useEffect, useMemo, useRef, useState } from "react";
import { localizeNodeName, useI18n, type Messages } from "../i18n";
import type { ResolvedTheme } from "../theme";
import type { TreemapNodeView } from "../types";
import { formatBytes, formatCount, formatPercent } from "../utils/format";
import { buildNestedTreemapLayout, hitTestLayout, type LayoutBox } from "../utils/squarify";

interface TreemapCanvasProps {
  root: TreemapNodeView;
  maxDepth: number;
  selectedKey: string | null;
  resolvedTheme: ResolvedTheme;
  scanning?: boolean;
  onSelect: (node: TreemapNodeView) => void;
  onDrillDown: (node: TreemapNodeView) => void;
}

interface PaletteFamily {
  shades: [string, string, string, string, string, string];
  border: string;
  text: string;
  sub: string;
}

// Harmonious muted earthy palette inspired by architectural paper.
// Six gentle luminance steps per branch family keep depth 1..6 calm and legible.
const PALETTE: PaletteFamily[] = [
  {
    shades: ["#C9BCC6", "#C3B5C0", "#BDAEB9", "#B7A7B3", "#B1A0AD", "#AB99A7"],
    border: "#F4F1EC",
    text: "#231F22",
    sub: "#4C444A",
  },
  {
    shades: ["#CEB29E", "#C8A994", "#C2A18A", "#BC9981", "#B69178", "#B08970"],
    border: "#F4F1EC",
    text: "#261E19",
    sub: "#524237",
  },
  {
    shades: ["#D4C9A5", "#CDC19B", "#C6B991", "#BFB187", "#B8A97E", "#B1A175"],
    border: "#F4F1EC",
    text: "#252218",
    sub: "#514A36",
  },
  {
    shades: ["#B8C7C4", "#B0C1BD", "#A8BBB7", "#A0B4B0", "#98AEA9", "#91A8A3"],
    border: "#F4F1EC",
    text: "#1B2422",
    sub: "#3B4A47",
  },
  {
    shades: ["#BCC6B4", "#B3BEA9", "#AAB69F", "#A2AF96", "#9AA78D", "#92A085"],
    border: "#F4F1EC",
    text: "#1E241B",
    sub: "#414B3C",
  },
  {
    shades: ["#CEB6B5", "#C7ACAB", "#C0A3A1", "#B99A98", "#B2918F", "#AB8886"],
    border: "#F4F1EC",
    text: "#261D1D",
    sub: "#503F3F",
  },
  {
    shades: ["#B7C1CE", "#AEB9C7", "#A5B1C0", "#9CA9B9", "#94A1B2", "#8C9AAB"],
    border: "#F4F1EC",
    text: "#1B2026",
    sub: "#3C4652",
  },
];

const DARK_PALETTE: PaletteFamily[] = [
  {
    shades: ["#3E353C", "#423840", "#473C44", "#4B4049", "#50444D", "#544852"],
    border: "#1C1A17",
    text: "#F2EDE6",
    sub: "#C4BCB2",
  },
  {
    shades: ["#44332A", "#48362D", "#4C392F", "#503C32", "#543F35", "#584338"],
    border: "#1C1A17",
    text: "#F2EDE6",
    sub: "#C4BCB2",
  },
  {
    shades: ["#3E3927", "#423D2A", "#46402D", "#4A4430", "#4E4833", "#524C36"],
    border: "#1C1A17",
    text: "#F2EDE6",
    sub: "#C4BCB2",
  },
  {
    shades: ["#2B3A37", "#2F3E3B", "#33433F", "#374743", "#3B4C48", "#3F504C"],
    border: "#1C1A17",
    text: "#F2EDE6",
    sub: "#C4BCB2",
  },
  {
    shades: ["#30392D", "#343E30", "#384234", "#3C4637", "#404B3B", "#444F3E"],
    border: "#1C1A17",
    text: "#F2EDE6",
    sub: "#C4BCB2",
  },
  {
    shades: ["#463333", "#4A3636", "#4F3A3A", "#533E3E", "#574141", "#5C4545"],
    border: "#1C1A17",
    text: "#F2EDE6",
    sub: "#C4BCB2",
  },
  {
    shades: ["#2D3642", "#313A47", "#353F4C", "#394351", "#3D4857", "#414C5C"],
    border: "#1C1A17",
    text: "#F2EDE6",
    sub: "#C4BCB2",
  },
];

const FONT_STACK = '-apple-system, BlinkMacSystemFont, "SF Pro Text", "PingFang SC", sans-serif';

export function TreemapCanvas({
  root,
  maxDepth,
  selectedKey,
  resolvedTheme,
  scanning = false,
  onSelect,
  onDrillDown,
}: TreemapCanvasProps) {
  const { locale, messages } = useI18n();
  const containerRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const [size, setSize] = useState({ width: 820, height: 480 });
  const [hoveredBox, setHoveredBox] = useState<LayoutBox | null>(null);
  const [cursorPos, setCursorPos] = useState({ x: 0, y: 0 });

  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;
    const observer = new ResizeObserver((entries) => {
      const rect = entries[0]?.contentRect;
      if (rect && rect.width > 10 && rect.height > 10) {
        setSize({
          width: Math.floor(rect.width),
          height: Math.floor(rect.height),
        });
      }
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  const boxes = useMemo(() => {
    return buildNestedTreemapLayout(
      root,
      { x: 6, y: 6, w: Math.max(0, size.width - 12), h: Math.max(0, size.height - 12) },
      maxDepth,
    );
  }, [root, maxDepth, size.width, size.height]);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const dpr = window.devicePixelRatio || 1;
    canvas.width = Math.max(1, Math.floor(size.width * dpr));
    canvas.height = Math.max(1, Math.floor(size.height * dpr));
    canvas.style.width = `${size.width}px`;
    canvas.style.height = `${size.height}px`;

    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    const isDark = resolvedTheme === "dark";
    const activePalette = isDark ? DARK_PALETTE : PALETTE;

    ctx.save();
    ctx.scale(dpr, dpr);
    ctx.clearRect(0, 0, size.width, size.height);
    ctx.fillStyle = isDark ? "#1E1C19" : "#F7F5F0";
    drawRoundedRect(ctx, 0, 0, size.width, size.height, 8);
    ctx.fill();

    // Draw shallow-to-deep so child rectangles paint cleanly inside parent containers.
    const ordered = [...boxes].sort((a, b) => a.depth - b.depth);

    for (const box of ordered) {
      const palette = activePalette[box.colorIndex % activePalette.length];
      const { x, y, w, h } = box.rect;
      const isSelected = selectedKey === box.node.key;
      const isHovered = hoveredBox?.node.key === box.node.key;

      const shadeIdx = Math.max(0, Math.min(box.depth - 1, palette.shades.length - 1));
      let fill = palette.shades[shadeIdx];
      if (box.node.kind === "summary" || box.node.aggregated) {
        fill = palette.shades[Math.min(shadeIdx + 1, palette.shades.length - 1)];
      }

      const radius = box.depth === 1 ? 6 : box.depth <= 3 ? 4 : 3;
      drawRoundedRect(ctx, x, y, w, h, radius);
      ctx.fillStyle = fill;
      ctx.fill();

      if (isHovered && !isSelected) {
        drawRoundedRect(ctx, x, y, w, h, radius);
        ctx.fillStyle = isDark ? "rgba(255, 255, 255, 0.09)" : "rgba(255, 255, 255, 0.16)";
        ctx.fill();
      }

      // Crisp inner light separator border
      drawRoundedRect(ctx, x + 0.5, y + 0.5, Math.max(0, w - 1), Math.max(0, h - 1), radius);
      ctx.lineWidth = box.depth === 1 ? 1.2 : box.depth <= 3 ? 1 : 0.85;
      ctx.strokeStyle = palette.border;
      ctx.stroke();

      // Label rendering
      ctx.save();
      drawRoundedRect(ctx, x + 1, y + 1, Math.max(0, w - 2), Math.max(0, h - 2), Math.max(1, radius - 1));
      ctx.clip();

      if (box.isContainer) {
        // Compact header strip on container top edge: "FolderName  15 GB"
        const padX = box.depth <= 2 ? 8 : 6;
        const sizeLabel = formatBytes(box.node.allocated_bytes);
        const fontSize = box.depth === 1 ? 12.5 : box.depth === 2 ? 11.75 : 11;
        ctx.font = `400 ${fontSize - 0.5}px ${FONT_STACK}`;
        const sizeWidth = ctx.measureText(sizeLabel).width;
        const availNameW = w - padX * 2 - sizeWidth - 8;

        if (availNameW > 24) {
          const textY = y + box.headerHeight * 0.69;
          const nameWidth = drawNodeLabel(
            ctx,
            box.node,
            messages,
            x + padX,
            textY,
            availNameW,
            fontSize,
            palette,
          );

          ctx.font = `400 ${fontSize - 0.5}px ${FONT_STACK}`;
          ctx.fillStyle = palette.sub;
          ctx.fillText(sizeLabel, x + padX + nameWidth + 7, textY);
        }
      } else if (w >= 46 && h >= 28) {
        // Leaf block: title + size stacked cleanly inside the rectangle
        const padX = box.depth <= 3 ? 10 : 8;
        const padY = box.depth <= 3 ? 12 : 9;
        const titleSize = w >= 120 && h >= 64 ? 13.5 : box.depth >= 4 ? 11.25 : 12;
        const sizeFontSize = titleSize - 1;

        const startY = h >= 88 ? y + h * 0.44 : y + padY + titleSize * 0.85;
        drawNodeLabel(ctx, box.node, messages, x + padX, startY, w - padX * 2, titleSize, palette);

        if (h >= 42) {
          ctx.font = `400 ${sizeFontSize}px ${FONT_STACK}`;
          ctx.fillStyle = palette.sub;
          const sizeStr = formatBytes(box.node.allocated_bytes);
          ctx.fillText(fitText(ctx, sizeStr, w - padX * 2), x + padX, startY + titleSize + 5);
        }
      }

      ctx.restore();
    }

    // Draw selected frame on top so it's never occluded by sibling borders.
    if (selectedKey) {
      const selected = boxes.find((b) => b.node.key === selectedKey);
      if (selected) {
        const { x, y, w, h } = selected.rect;
        const radius = selected.depth === 1 ? 6 : selected.depth <= 3 ? 4 : 3;
        drawRoundedRect(ctx, x + 1, y + 1, Math.max(0, w - 2), Math.max(0, h - 2), radius);
        ctx.lineWidth = 2;
        ctx.strokeStyle = isDark ? "#F2EDE6" : "#1E1B18";
        ctx.stroke();
      }
    }

    ctx.restore();
  }, [boxes, hoveredBox, messages, resolvedTheme, selectedKey, size.width, size.height]);

  function locateEvent(e: React.MouseEvent<HTMLCanvasElement>): LayoutBox | null {
    const rect = e.currentTarget.getBoundingClientRect();
    const x = e.clientX - rect.left;
    const y = e.clientY - rect.top;
    setCursorPos({ x, y });
    return hitTestLayout(boxes, x, y);
  }

  return (
    <div className={`treemap-stage${scanning ? " is-scanning" : ""}`} ref={containerRef}>
      {root.children.length === 0 ? (
        <div className="treemap-empty">{messages.treemap.empty}</div>
      ) : (
        <>
          <canvas
            ref={canvasRef}
            className="treemap-canvas"
            onMouseMove={(e) => {
              setHoveredBox(locateEvent(e));
            }}
            onMouseLeave={() => setHoveredBox(null)}
            onClick={(e) => {
              const hit = locateEvent(e);
              if (hit) onSelect(hit.node);
            }}
            onDoubleClick={(e) => {
              const hit = locateEvent(e);
              if (hit && hit.node.kind === "directory" && hit.node.node_id !== null) {
                onDrillDown(hit.node);
              }
            }}
          />

          {hoveredBox && (() => {
            const folded = hoveredBox.node.folded_segments;
            const isFolded = Boolean(folded && folded.length > 1);
            const tooltipMaxW = isFolded ? 310 : 250;
            const tooltipEstH = isFolded ? 116 : 86;
            return (
              <div
                className="treemap-tooltip"
                style={{
                  left: Math.min(cursorPos.x + 14, Math.max(12, size.width - tooltipMaxW)),
                  top: Math.min(cursorPos.y + 14, Math.max(12, size.height - tooltipEstH)),
                }}
              >
                <div className="tooltip-name">
                  {isFolded && folded ? (
                    <>
                      {folded.map((seg, idx) => (
                        <span key={`${seg}-${idx}`}>
                          {idx > 0 && <span className="tooltip-sep"> / </span>}
                          {seg}
                        </span>
                      ))}
                      {hoveredBox.node.kind === "directory" && hoveredBox.node.aggregated && (
                        <span className="tooltip-sep"> · {messages.summary.suffix}</span>
                      )}
                    </>
                  ) : (
                    localizeNodeName(hoveredBox.node, messages)
                  )}
                </div>
                <div className="tooltip-meta">
                  <span>{formatBytes(hoveredBox.node.allocated_bytes)}</span>
                  <span>{formatPercent(hoveredBox.node.allocated_bytes, root.allocated_bytes)}</span>
                  <span>
                    {messages.treemap.fileCount(
                      formatCount(hoveredBox.node.file_count, locale),
                      hoveredBox.node.file_count,
                    )}
                  </span>
                </div>
                {isFolded && folded && (
                  <div className="tooltip-folded">
                    {messages.treemap.foldedHint(folded.length, hoveredBox.node.path)}
                  </div>
                )}
              </div>
            );
          })()}
        </>
      )}
    </div>
  );
}

function drawRoundedRect(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  r: number,
) {
  const radius = Math.min(r, w / 2, h / 2);
  ctx.beginPath();
  ctx.moveTo(x + radius, y);
  ctx.lineTo(x + w - radius, y);
  ctx.quadraticCurveTo(x + w, y, x + w, y + radius);
  ctx.lineTo(x + w, y + h - radius);
  ctx.quadraticCurveTo(x + w, y + h, x + w - radius, y + h);
  ctx.lineTo(x + radius, y + h);
  ctx.quadraticCurveTo(x, y + h, x, y + h - radius);
  ctx.lineTo(x, y + radius);
  ctx.quadraticCurveTo(x, y, x + radius, y);
  ctx.closePath();
}

function drawNodeLabel(
  ctx: CanvasRenderingContext2D,
  node: TreemapNodeView,
  messages: Messages,
  x: number,
  y: number,
  maxWidth: number,
  fontSize: number,
  palette: PaletteFamily,
): number {
  const boldFont = `600 ${fontSize}px ${FONT_STACK}`;
  const sepFont = `400 ${Math.max(10, fontSize - 0.5)}px ${FONT_STACK}`;

  ctx.font = boldFont;
  const isFolded = Boolean(node.folded_segments && node.folded_segments.length > 1);

  if (!isFolded) {
    const fitted = fitText(ctx, localizeNodeName(node, messages), maxWidth);
    ctx.fillStyle = palette.text;
    ctx.fillText(fitted, x, y);
    return ctx.measureText(fitted).width;
  }

  const baseChain = node.folded_segments!.join(" / ");
  const fullChain =
    node.kind === "directory" && node.aggregated
      ? `${baseChain} · ${messages.summary.suffix}`
      : baseChain;
  const fitted = fitText(ctx, fullChain, maxWidth);
  const parts = fitted.split(" / ");
  let cursorX = x;

  parts.forEach((part, idx) => {
    if (idx > 0) {
      ctx.font = sepFont;
      ctx.fillStyle = palette.sub;
      const sep = " / ";
      ctx.fillText(sep, cursorX, y);
      cursorX += ctx.measureText(sep).width;
    }
    ctx.font = boldFont;
    ctx.fillStyle = palette.text;
    ctx.fillText(part, cursorX, y);
    cursorX += ctx.measureText(part).width;
  });

  return cursorX - x;
}

function fitText(ctx: CanvasRenderingContext2D, text: string, maxWidth: number): string {
  if (maxWidth <= 8) return "";
  if (ctx.measureText(text).width <= maxWidth) return text;
  const ellipsis = "…";
  const ellipsisW = ctx.measureText(ellipsis).width;
  let lo = 0;
  let hi = text.length;
  while (lo < hi) {
    const mid = Math.ceil((lo + hi) / 2);
    if (ctx.measureText(text.slice(0, mid)).width + ellipsisW <= maxWidth) {
      lo = mid;
    } else {
      hi = mid - 1;
    }
  }
  return lo > 0 ? text.slice(0, lo) + ellipsis : "";
}

const segmenter = new Intl.Segmenter(undefined, { granularity: "grapheme" });

/** Fit a label to its measured width without splitting emoji or combining marks. */
export function middleEllipsis(
  text: string,
  maxWidth: number,
  measure: (text: string) => number,
): string {
  if (measure(text) <= maxWidth) return text;
  if (maxWidth <= 0 || measure("…") > maxWidth) return "";
  const chars = Array.from(segmenter.segment(text), (part) => part.segment);
  const dot = chars.lastIndexOf(".");
  const extension = dot > 0 && chars.length - dot <= 16 ? chars.length - dot : 0;
  const candidate = (keep: number) => {
    const tail = Math.min(Math.max(0, keep - 1), Math.max(Math.floor(keep / 2), extension));
    return chars.slice(0, keep - tail).join("") + "…" + (tail ? chars.slice(-tail).join("") : "");
  };
  let low = 0;
  let high = chars.length - 1;
  while (low < high) {
    const mid = Math.ceil((low + high) / 2);
    if (measure(candidate(mid)) <= maxWidth) low = mid;
    else high = mid - 1;
  }
  return candidate(low);
}

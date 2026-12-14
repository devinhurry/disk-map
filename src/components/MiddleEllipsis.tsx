import { useLayoutEffect, useRef, useState } from "react";
import { middleEllipsis } from "../utils/ellipsis";

let context: CanvasRenderingContext2D | null = null;

export function MiddleEllipsis({
  text,
  className,
  title,
}: {
  text: string;
  className?: string;
  title?: string;
}) {
  const ref = useRef<HTMLSpanElement>(null);
  const [label, setLabel] = useState(text);
  useLayoutEffect(() => {
    const element = ref.current;
    if (!element) return;
    let active = true;
    const update = () => {
      if (!active) return;
      context ??= document.createElement("canvas").getContext("2d");
      if (!context) return;
      const style = getComputedStyle(element);
      context.font =
        style.font ||
        `${style.fontStyle} ${style.fontWeight} ${style.fontSize} ${style.fontFamily}`;
      const spacing = parseFloat(style.letterSpacing) || 0;
      const measure = (value: string) =>
        context!.measureText(value).width + Math.max(0, Array.from(value).length - 1) * spacing;
      setLabel(middleEllipsis(text, element.clientWidth, measure));
    };
    const observer = new ResizeObserver(update);
    observer.observe(element);
    update();
    void document.fonts.ready.then(update);
    return () => {
      active = false;
      observer.disconnect();
    };
  }, [text]);
  return (
    <span
      ref={ref}
      className={`middle-ellipsis ${className ?? ""}`}
      title={title ?? text}
      aria-label={text}
    >
      {label}
    </span>
  );
}

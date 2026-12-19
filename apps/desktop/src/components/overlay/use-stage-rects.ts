import { useLayoutEffect, useState, type RefObject } from "react";

export interface StageRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/**
 * Resolves `[data-ff-target="<id>"]` elements inside the stage to rectangles in
 * stage-local CSS pixels. In the real app the Rust core sends these boxes in
 * overlay coordinates (already DPI-mapped); here we read them from the DOM.
 */
export function useStageRects(
  stageRef: RefObject<HTMLElement | null>,
  ids: string[],
  deps: unknown[] = []
): Record<string, StageRect> {
  const [rects, setRects] = useState<Record<string, StageRect>>({});
  const key = ids.join("|");

  useLayoutEffect(() => {
    const stage = stageRef.current;
    if (!stage) return;
    const measure = () => {
      const base = stage.getBoundingClientRect();
      const next: Record<string, StageRect> = {};
      for (const id of ids) {
        const el = stage.querySelector<HTMLElement>(`[data-ff-target="${CSS.escape(id)}"]`);
        if (!el) continue;
        const r = el.getBoundingClientRect();
        next[id] = { x: r.left - base.left, y: r.top - base.top, w: r.width, h: r.height };
      }
      setRects(next);
    };
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(stage);
    // Second pass after layout/animations settle (e.g. window enter animation).
    const t = window.setTimeout(measure, 320);
    return () => {
      ro.disconnect();
      window.clearTimeout(t);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [stageRef, key, ...deps]);

  return rects;
}

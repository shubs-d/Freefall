import { AnimatePresence, motion } from "framer-motion";
import type { RefObject } from "react";
import { useFreefall, type Annotation } from "../../store/freefall";
import { useStageRects, type StageRect } from "./use-stage-rects";

const GAP = 6;
const REACH = 78;

function geometry(a: Annotation, r: StageRect) {
  const cx = r.x + r.w / 2;
  const cy = r.y + r.h / 2;
  switch (a.placement) {
    case "right": {
      const end = { x: r.x + r.w + GAP, y: cy };
      const start = { x: end.x + REACH, y: end.y - 30 };
      return { start, end, ctrl: { x: (start.x + end.x) / 2, y: start.y + 2 }, transform: "translate(0,-50%)" };
    }
    case "left": {
      const end = { x: r.x - GAP - (a.shape === "circle" ? 14 : 0), y: cy };
      const start = { x: end.x - REACH, y: end.y - 34 };
      return { start, end, ctrl: { x: (start.x + end.x) / 2, y: start.y + 2 }, transform: "translate(-100%,-50%)" };
    }
    case "top": {
      const end = { x: cx, y: r.y - GAP };
      const start = { x: end.x - 46, y: end.y - REACH };
      return { start, end, ctrl: { x: start.x + 2, y: (start.y + end.y) / 2 }, transform: "translate(-50%,-100%)" };
    }
    case "bottom": {
      const end = { x: cx, y: r.y + r.h + GAP };
      const start = { x: end.x - 46, y: end.y + REACH };
      return { start, end, ctrl: { x: start.x + 2, y: (start.y + end.y) / 2 }, transform: "translate(-50%,0)" };
    }
  }
}

/**
 * Guide-mode primitives: bounding boxes / circles, curved vector arrows, numbered
 * step badges and high-contrast callouts. Callouts use a fixed near-black card in
 * both themes so they stay legible over any light or dark application.
 */
export function GuideAnnotations({ stageRef }: { stageRef: RefObject<HTMLElement | null> }) {
  const annotations = useFreefall((s) => s.annotations);
  const scene = useFreefall((s) => s.scene);
  const rects = useStageRects(
    stageRef,
    annotations.map((a) => a.target),
    [scene]
  );

  return (
    <div className="pointer-events-none absolute inset-0" aria-live="polite">
      <svg className="absolute inset-0 h-full w-full overflow-visible" aria-hidden>
        <defs>
          <marker id="ff-arrowhead" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
            <path d="M0 0 L10 5 L0 10 z" fill="#22D3EE" />
          </marker>
        </defs>
        {annotations.map((a) => {
          const r = rects[a.target];
          if (!r) return null;
          const g = geometry(a, r);
          const d = `M ${g.start.x} ${g.start.y} Q ${g.ctrl.x} ${g.ctrl.y} ${g.end.x} ${g.end.y}`;
          return (
            <g key={a.id}>
              <motion.path d={d} fill="none" stroke="rgba(0,0,0,0.45)" strokeWidth={4} strokeLinecap="round"
                initial={{ pathLength: 0 }} animate={{ pathLength: 1 }} transition={{ duration: 0.45, delay: 0.15 }} />
              <motion.path d={d} fill="none" stroke="#22D3EE" strokeWidth={2} strokeLinecap="round" markerEnd="url(#ff-arrowhead)"
                initial={{ pathLength: 0 }} animate={{ pathLength: 1 }} transition={{ duration: 0.45, delay: 0.15 }} />
            </g>
          );
        })}
      </svg>

      <AnimatePresence>
        {annotations.map((a) => {
          const r = rects[a.target];
          if (!r) return null;
          const g = geometry(a, r);
          const circle = a.shape === "circle";
          const size = Math.max(r.w, r.h) + 26;
          return (
            <div key={a.id}>
              <motion.div
                initial={{ opacity: 0, scale: 0.92 }}
                animate={{ opacity: 1, scale: 1 }}
                exit={{ opacity: 0 }}
                transition={{ type: "spring", stiffness: 380, damping: 28 }}
                className={circle ? "absolute rounded-full" : "absolute rounded-lg"}
                style={{
                  left: circle ? r.x + r.w / 2 - size / 2 : r.x - 5,
                  top: circle ? r.y + r.h / 2 - size / 2 : r.y - 5,
                  width: circle ? size : r.w + 10,
                  height: circle ? size : r.h + 10,
                  border: "2px solid #22D3EE",
                  background: "rgba(34,211,238,0.08)",
                  boxShadow: "0 0 0 1px rgba(0,0,0,0.45), 0 0 0 5px rgba(34,211,238,0.14)"
                }}
              >
                <span className="absolute -left-2.5 -top-2.5 flex h-5 w-5 items-center justify-center rounded-full bg-[#22D3EE] font-mono text-[11px] font-bold text-[#04141A] shadow-[0_0_0_2px_#0B0D10]">
                  {a.step}
                </span>
              </motion.div>

              <div className="absolute" style={{ left: g.start.x, top: g.start.y, transform: g.transform }}>
                <motion.div
                  initial={{ opacity: 0, y: 4 }}
                  animate={{ opacity: 1, y: 0 }}
                  exit={{ opacity: 0 }}
                  transition={{ duration: 0.25, delay: 0.3 }}
                  className="min-w-[150px] max-w-[220px] rounded-lg border border-white/10 bg-[#0B0D10]/95 px-3 py-2 text-white shadow-[0_12px_32px_-8px_rgba(0,0,0,0.6)]"
                >
                  <div className="flex items-center gap-2 text-[12.5px] font-semibold">
                    <span className="font-mono text-[11px] text-[#22D3EE]">{a.step}</span>
                    {a.label}
                  </div>
                  {a.detail && <div className="mt-0.5 text-[11.5px] text-white/65">{a.detail}</div>}
                </motion.div>
              </div>
            </div>
          );
        })}
      </AnimatePresence>
    </div>
  );
}

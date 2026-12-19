import { AnimatePresence, motion, useReducedMotion } from "framer-motion";
import { useEffect, useRef, useState, type RefObject } from "react";
import { useFreefall } from "../../store/freefall";
import { useStageRects } from "./use-stage-rects";

interface Ripple {
  id: number;
  x: number;
  y: number;
}

/**
 * Ghost cursor: leads the real cursor so the user always sees where Freefall is
 * about to act. The cyan halo follows on a softer spring, producing a subtle trail.
 */
export function GhostCursor({ stageRef }: { stageRef: RefObject<HTMLElement | null> }) {
  const target = useFreefall((s) => s.cursorTarget);
  const clickSeq = useFreefall((s) => s.clickSeq);
  const speed = useFreefall((s) => s.cursorSpeed);
  const status = useFreefall((s) => s.status);
  const renaming = useFreefall((s) => s.files.renaming);
  const scene = useFreefall((s) => s.scene);
  const reduced = useReducedMotion();

  const rects = useStageRects(stageRef, target ? [target] : [], [renaming, scene]);
  const [pos, setPos] = useState<{ x: number; y: number } | null>(null);
  const [ripples, setRipples] = useState<Ripple[]>([]);
  const lastClick = useRef(clickSeq);

  const rect = target ? rects[target] : undefined;
  useEffect(() => {
    if (!rect) return;
    setPos({ x: rect.x + Math.min(rect.w / 2, 72), y: rect.y + rect.h / 2 });
  }, [rect?.x, rect?.y, rect?.w, rect?.h]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    if (clickSeq === lastClick.current || !pos) return;
    lastClick.current = clickSeq;
    const ripple = { id: clickSeq, ...pos };
    setRipples((r) => [...r, ripple]);
    const t = window.setTimeout(() => setRipples((r) => r.filter((x) => x.id !== ripple.id)), 750);
    return () => window.clearTimeout(t);
  }, [clickSeq, pos]);

  const visible = pos !== null && status !== "idle" && status !== "stopped";
  const duration = reduced ? 0 : Math.max(0.25, 0.75 / speed);

  return (
    <div className="pointer-events-none absolute inset-0" aria-hidden>
      <AnimatePresence>
        {ripples.map((r) => (
          <motion.span
            key={r.id}
            className="absolute h-10 w-10 rounded-full border-2 border-accent"
            style={{ left: r.x - 20, top: r.y - 20 }}
            initial={{ scale: 0.3, opacity: 0.9 }}
            animate={{ scale: 1.9, opacity: 0 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.6, ease: [0.22, 1, 0.36, 1] }}
          />
        ))}
      </AnimatePresence>

      {visible && pos && (
        <>
          <motion.span
            className="absolute h-12 w-12 rounded-full bg-accent/30 blur-md"
            initial={false}
            animate={{ x: pos.x - 24, y: pos.y - 24 }}
            transition={{ duration: duration * 1.25, ease: [0.22, 1, 0.36, 1] }}
          />
          <motion.div
            className="absolute left-0 top-0"
            initial={false}
            animate={{ x: pos.x - 3, y: pos.y - 2 }}
            transition={{ duration, ease: [0.33, 1, 0.68, 1] }}
          >
            <svg width="22" height="24" viewBox="0 0 22 24" className="drop-shadow-[0_2px_4px_rgba(0,0,0,0.45)]">
              <path
                d="M3 2 L3 19 L7.6 14.8 L10.7 21.6 L13.6 20.4 L10.6 13.6 L16.8 13.6 Z"
                fill="#FFFFFF"
                stroke="#0B0D10"
                strokeWidth="1.3"
                strokeLinejoin="round"
              />
            </svg>
            <span className="absolute left-4 top-5 whitespace-nowrap rounded-md bg-accent px-1.5 py-0.5 text-[10px] font-semibold text-[#04141A] shadow-pop">
              Freefall
            </span>
          </motion.div>
        </>
      )}
    </div>
  );
}

import { motion } from "framer-motion";
import { ShieldAlert, Terminal, Mail, Trash2, CreditCard } from "lucide-react";
import { useEffect, useState } from "react";
import type { Confirmation } from "../../mock/data";
import { Button } from "../ui/button";
import { Checkbox } from "../ui/controls";
import { Badge, Kbd } from "../ui/primitives";

const KIND_ICON = {
  command: Terminal,
  message: Mail,
  target: CreditCard
};

/**
 * Surface C — Safety & Action Confirmation Card.
 * Triggered whenever the deterministic policy engine intercepts a Sensitive action.
 */
export function ConfirmationCard({
  item,
  onAllow,
  onDeny
}: {
  item: Confirmation;
  onAllow: (alwaysInApp: boolean) => void;
  onDeny: () => void;
}) {
  const [always, setAlways] = useState(false);

  useEffect(() => {
    setAlways(false);
  }, [item.id]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        onDeny();
      } else if (e.key === "Enter" && !e.shiftKey) {
        e.preventDefault();
        onAllow(always);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [always, onAllow, onDeny]);

  const Icon = item.id === "delete" ? Trash2 : KIND_ICON[item.previewKind];

  return (
    <motion.div
      role="alertdialog"
      aria-modal="true"
      aria-labelledby="ff-confirm-title"
      aria-describedby="ff-confirm-desc"
      initial={{ opacity: 0, y: 10, scale: 0.98 }}
      animate={{ opacity: 1, y: 0, scale: 1 }}
      exit={{ opacity: 0, y: 6, scale: 0.98 }}
      transition={{ type: "spring", stiffness: 420, damping: 32 }}
      className="ff-glass relative w-[480px] max-w-[calc(100vw-32px)] overflow-hidden rounded-2xl border-l-[3px] border-l-warning shadow-glass"
    >
      <div className="p-5">
        <div className="flex items-center justify-between gap-3">
          <Badge tone="warning">
            <ShieldAlert className="h-3 w-3" />
            Sensitive Action · {item.category}
          </Badge>
          <span className="font-mono text-2xs text-fg-subtle">{item.app}</span>
        </div>

        <h2 id="ff-confirm-title" className="mt-3 text-[15px] font-semibold tracking-[-0.01em] text-fg">
          {item.title}
        </h2>
        <p id="ff-confirm-desc" className="mt-1 text-[13px] leading-relaxed text-fg-muted">
          {item.explanation}
        </p>

        {/* Exact action preview */}
        <div className="mt-4 overflow-hidden rounded-xl border border-line bg-sunken/80">
          <div className="flex items-center justify-between border-b border-line px-3 py-1.5 text-2xs text-fg-subtle">
            <span className="flex items-center gap-1.5">
              <Icon className="h-3 w-3" />
              Exact preview
            </span>
            <span>{item.rule}</span>
          </div>
          <pre className="overflow-x-auto px-3.5 py-3 font-mono text-xs leading-relaxed text-fg whitespace-pre-wrap">
            {item.preview}
          </pre>
        </div>

        {/* Always-allow muted option */}
        <div className="mt-4">
          <Checkbox
            id={`always-${item.id}`}
            checked={always}
            onCheckedChange={setAlways}
            label={
              <span>
                Always allow <strong className="font-medium text-fg">{item.category.toLowerCase()}</strong> in{" "}
                <strong className="font-medium text-fg">{item.app}</strong>
              </span>
            }
          />
        </div>
      </div>

      {/* Keyboard-first footer */}
      <div className="flex items-center justify-between gap-2 border-t border-line bg-fg/[0.02] px-5 py-3">
        <span className="text-2xs text-fg-subtle">Policy enforced outside the model</span>
        <div className="flex items-center gap-2">
          <Button variant="secondary" onClick={onDeny}>
            Deny <Kbd className="ml-1">Esc</Kbd>
          </Button>
          <Button variant="warning" onClick={() => onAllow(always)}>
            Allow Once <Kbd className="ml-1 border-black/20 bg-black/10 text-[#1A1204]">Enter</Kbd>
          </Button>
        </div>
      </div>
    </motion.div>
  );
}

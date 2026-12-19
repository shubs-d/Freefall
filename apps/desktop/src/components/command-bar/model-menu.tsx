import * as Dropdown from "@radix-ui/react-dropdown-menu";
import { Check, ChevronDown, Cloud, HardDrive } from "lucide-react";
import { MODELS } from "../../mock/data";
import { selectModel, useFreefall } from "../../store/freefall";
import { cn } from "../../lib/utils";
import { StatusDot } from "../ui/primitives";

/** Model badge with privacy indicator; opens a picker grouped by Local / BYOK. */
export function ModelMenu() {
  const model = useFreefall(selectModel);
  const setModel = useFreefall((s) => s.setModel);

  const group = (local: boolean) => MODELS.filter((m) => m.local === local);

  return (
    <Dropdown.Root>
      <Dropdown.Trigger
        className="ff-focus group inline-flex h-7 max-w-[190px] shrink-0 items-center gap-1.5 rounded-md px-2 text-xs text-fg-muted transition-colors hover:bg-fg/[0.06] hover:text-fg"
        aria-label={`Model: ${model.label} via ${model.provider}, ${model.local ? "runs locally" : "bring your own key"}`}
      >
        <StatusDot tone={model.local ? "success" : "neutral"} />
        <span className="font-medium text-fg">{model.local ? "Local" : "BYOK"}</span>
        <span className="text-fg-subtle">·</span>
        <span className="truncate">{model.label}</span>
        <ChevronDown className="h-3 w-3 shrink-0 opacity-60 transition-transform group-data-[state=open]:rotate-180" />
      </Dropdown.Trigger>
      <Dropdown.Portal>
        <Dropdown.Content
          sideOffset={8}
          align="start"
          className="z-[100] w-[300px] rounded-xl border border-line bg-elevated p-1 shadow-glass"
        >
          {[true, false].map((local) => (
            <Dropdown.Group key={String(local)}>
              <Dropdown.Label className="flex items-center gap-1.5 px-2 pb-1 pt-2 ff-label">
                {local ? <HardDrive className="h-3 w-3" /> : <Cloud className="h-3 w-3" />}
                {local ? "Local — nothing leaves this PC" : "Bring your own key"}
              </Dropdown.Label>
              {group(local).map((m) => (
                <Dropdown.Item
                  key={m.id}
                  onSelect={() => setModel(m.id)}
                  className={cn(
                    "flex cursor-pointer items-center gap-2 rounded-lg px-2 py-1.5 text-[13px] text-fg outline-none",
                    "data-[highlighted]:bg-fg/[0.06]"
                  )}
                >
                  <StatusDot tone={m.local ? "success" : "neutral"} />
                  <span className="flex-1 truncate">{m.label}</span>
                  <span className="font-mono text-2xs text-fg-subtle">{m.provider}</span>
                  <Check className={cn("h-3.5 w-3.5 text-accent-ink", m.id === model.id ? "opacity-100" : "opacity-0")} />
                </Dropdown.Item>
              ))}
            </Dropdown.Group>
          ))}
        </Dropdown.Content>
      </Dropdown.Portal>
    </Dropdown.Root>
  );
}

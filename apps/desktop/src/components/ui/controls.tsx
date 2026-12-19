import * as CheckboxPrimitive from "@radix-ui/react-checkbox";
import * as SliderPrimitive from "@radix-ui/react-slider";
import * as SwitchPrimitive from "@radix-ui/react-switch";
import * as ToggleGroup from "@radix-ui/react-toggle-group";
import * as TooltipPrimitive from "@radix-ui/react-tooltip";
import { Check } from "lucide-react";
import { forwardRef, type InputHTMLAttributes, type ReactNode, type SelectHTMLAttributes } from "react";
import { cn } from "../../lib/utils";

/* --------------------------------- Switch -------------------------------- */
export function Switch({
  checked,
  onCheckedChange,
  label,
  tone = "accent",
  size = "md"
}: {
  checked: boolean;
  onCheckedChange: (v: boolean) => void;
  label: string;
  tone?: "accent" | "success";
  size?: "sm" | "md";
}) {
  return (
    <SwitchPrimitive.Root
      checked={checked}
      onCheckedChange={onCheckedChange}
      aria-label={label}
      className={cn(
        "ff-focus relative inline-flex shrink-0 cursor-pointer items-center rounded-full border border-line bg-fg/10 transition-colors duration-200 ease-calm",
        tone === "accent" ? "data-[state=checked]:bg-accent" : "data-[state=checked]:bg-success",
        "data-[state=checked]:border-transparent",
        size === "md" ? "h-5 w-9" : "h-4 w-7"
      )}
    >
      <SwitchPrimitive.Thumb
        className={cn(
          "block rounded-full bg-white shadow-sm transition-transform duration-200 ease-calm",
          size === "md"
            ? "h-4 w-4 translate-x-0.5 data-[state=checked]:translate-x-[18px]"
            : "h-3 w-3 translate-x-0.5 data-[state=checked]:translate-x-[14px]"
        )}
      />
    </SwitchPrimitive.Root>
  );
}

/* ------------------------------- Segmented ------------------------------- */
export interface SegmentOption<T extends string> {
  value: T;
  label: ReactNode;
  icon?: ReactNode;
  title?: string;
}

export function Segmented<T extends string>({
  value,
  onValueChange,
  options,
  label,
  size = "md",
  className
}: {
  value: T;
  onValueChange: (v: T) => void;
  options: SegmentOption<T>[];
  label: string;
  size?: "sm" | "md";
  className?: string;
}) {
  return (
    <ToggleGroup.Root
      type="single"
      value={value}
      onValueChange={(v) => v && onValueChange(v as T)}
      aria-label={label}
      className={cn("inline-flex items-center rounded-lg border border-line bg-fg/[0.03] p-0.5", className)}
    >
      {options.map((o) => (
        <ToggleGroup.Item
          key={o.value}
          value={o.value}
          title={o.title}
          aria-label={typeof o.label === "string" ? o.label : o.title}
          className={cn(
            "ff-focus inline-flex items-center gap-1.5 rounded-md font-medium text-fg-muted transition-colors duration-150 hover:text-fg",
            "data-[state=on]:bg-surface data-[state=on]:text-fg data-[state=on]:shadow-pop",
            size === "sm" ? "h-6 px-2 text-2xs" : "h-7 px-2.5 text-xs"
          )}
        >
          {o.icon}
          {o.label}
        </ToggleGroup.Item>
      ))}
    </ToggleGroup.Root>
  );
}

/* -------------------------------- Tooltip -------------------------------- */
export const TooltipProvider = TooltipPrimitive.Provider;

export function Tooltip({
  content,
  children,
  side = "top"
}: {
  content: ReactNode;
  children: ReactNode;
  side?: "top" | "bottom" | "left" | "right";
}) {
  return (
    <TooltipPrimitive.Root>
      <TooltipPrimitive.Trigger asChild>{children}</TooltipPrimitive.Trigger>
      <TooltipPrimitive.Portal>
        <TooltipPrimitive.Content
          side={side}
          sideOffset={6}
          className="z-[100] rounded-md border border-line bg-elevated px-2 py-1 text-2xs font-medium text-fg shadow-pop"
        >
          {content}
        </TooltipPrimitive.Content>
      </TooltipPrimitive.Portal>
    </TooltipPrimitive.Root>
  );
}

/* --------------------------------- Slider -------------------------------- */
export function Slider({
  value,
  onValueChange,
  min,
  max,
  step,
  label,
  className
}: {
  value: number;
  onValueChange: (v: number) => void;
  min: number;
  max: number;
  step: number;
  label: string;
  className?: string;
}) {
  return (
    <SliderPrimitive.Root
      value={[value]}
      onValueChange={([v]) => onValueChange(v)}
      min={min}
      max={max}
      step={step}
      aria-label={label}
      className={cn("relative flex h-5 w-full touch-none select-none items-center", className)}
    >
      <SliderPrimitive.Track className="relative h-1 grow overflow-hidden rounded-full bg-fg/10">
        <SliderPrimitive.Range className="absolute h-full bg-accent" />
      </SliderPrimitive.Track>
      <SliderPrimitive.Thumb
        aria-label={label}
        className="ff-focus block h-4 w-4 rounded-full border border-line-strong bg-white shadow-pop transition-transform hover:scale-110"
      />
    </SliderPrimitive.Root>
  );
}

/* -------------------------------- Checkbox ------------------------------- */
export function Checkbox({
  checked,
  onCheckedChange,
  id,
  label
}: {
  checked: boolean;
  onCheckedChange: (v: boolean) => void;
  id: string;
  label: ReactNode;
}) {
  return (
    <div className="flex items-center gap-2">
      <CheckboxPrimitive.Root
        id={id}
        checked={checked}
        onCheckedChange={(v) => onCheckedChange(v === true)}
        className="ff-focus flex h-4 w-4 shrink-0 items-center justify-center rounded border border-line-strong bg-surface data-[state=checked]:border-transparent data-[state=checked]:bg-fg"
      >
        <CheckboxPrimitive.Indicator>
          <Check className="h-3 w-3 text-bg" strokeWidth={3} />
        </CheckboxPrimitive.Indicator>
      </CheckboxPrimitive.Root>
      <label htmlFor={id} className="cursor-pointer select-none text-xs text-fg-muted">
        {label}
      </label>
    </div>
  );
}

/* ------------------------------ Input / Select --------------------------- */
const fieldBase =
  "ff-focus h-8 w-full rounded-lg border border-line bg-surface px-2.5 text-[13px] text-fg placeholder:text-fg-subtle transition-colors hover:border-line-strong focus-visible:border-accent/60";

export const Input = forwardRef<HTMLInputElement, InputHTMLAttributes<HTMLInputElement>>(function Input(
  { className, ...props },
  ref
) {
  return <input ref={ref} className={cn(fieldBase, className)} {...props} />;
});

export function Select({ className, children, ...props }: SelectHTMLAttributes<HTMLSelectElement>) {
  return (
    <select className={cn(fieldBase, "cursor-pointer appearance-none pr-7", className)} {...props}>
      {children}
    </select>
  );
}

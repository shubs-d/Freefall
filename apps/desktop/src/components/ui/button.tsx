import { cva, type VariantProps } from "class-variance-authority";
import { forwardRef, type ButtonHTMLAttributes } from "react";
import { cn } from "../../lib/utils";

const buttonVariants = cva(
  "ff-focus inline-flex select-none items-center justify-center gap-1.5 whitespace-nowrap font-medium transition-[background-color,border-color,color,box-shadow,transform] duration-150 ease-calm active:scale-[0.98] disabled:pointer-events-none disabled:opacity-45",
  {
    variants: {
      variant: {
        primary: "bg-fg text-bg hover:bg-fg/90",
        accent: "bg-accent text-[#04141A] hover:bg-accent/90",
        secondary: "border border-line bg-surface text-fg hover:border-line-strong hover:bg-elevated",
        ghost: "text-fg-muted hover:bg-fg/[0.06] hover:text-fg",
        danger: "bg-danger text-white hover:bg-danger/90",
        "danger-soft": "border border-danger/30 bg-danger/10 text-danger hover:bg-danger/15",
        warning: "bg-warning text-[#1A1204] hover:bg-warning/90"
      },
      size: {
        xs: "h-6 rounded-md px-2 text-2xs",
        sm: "h-7 rounded-md px-2.5 text-xs",
        md: "h-8 rounded-lg px-3 text-[13px]",
        lg: "h-10 rounded-lg px-4 text-sm",
        icon: "h-8 w-8 rounded-lg",
        "icon-sm": "h-7 w-7 rounded-md"
      }
    },
    defaultVariants: { variant: "secondary", size: "md" }
  }
);

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement>, VariantProps<typeof buttonVariants> {}

export const Button = forwardRef<HTMLButtonElement, ButtonProps>(function Button(
  { className, variant, size, type = "button", ...props },
  ref
) {
  return <button ref={ref} type={type} className={cn(buttonVariants({ variant, size }), className)} {...props} />;
});

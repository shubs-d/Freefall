import type { Config } from "tailwindcss";

/**
 * Freefall design system.
 *
 * All colors resolve to CSS variables defined in `src/styles/globals.css`, so the
 * same utility class (e.g. `bg-surface`, `text-fg-muted`, `ring-accent/60`) renders
 * correctly in both the dark (default) and light themes. Channel-style variables
 * (`--ff-bg: 11 13 16`) keep Tailwind's `/<alpha>` modifiers working.
 */
const channel = (name: string) => `rgb(var(${name}) / <alpha-value>)`;

export default {
  darkMode: "class",
  content: ["./index.html", "./src/**/*.{ts,tsx}"],
  theme: {
    extend: {
      colors: {
        bg: channel("--ff-bg"),
        surface: channel("--ff-surface"),
        elevated: channel("--ff-elevated"),
        sunken: channel("--ff-sunken"),
        fg: {
          DEFAULT: channel("--ff-fg"),
          muted: channel("--ff-fg-muted"),
          subtle: channel("--ff-fg-subtle")
        },
        accent: {
          DEFAULT: channel("--ff-accent"),
          ink: channel("--ff-accent-ink")
        },
        success: channel("--ff-success"),
        warning: channel("--ff-warning"),
        danger: channel("--ff-danger"),
        line: {
          DEFAULT: "var(--ff-line)",
          strong: "var(--ff-line-strong)"
        },
        glass: "var(--ff-glass)"
      },
      fontFamily: {
        sans: ['"Inter Variable"', "Inter", "ui-sans-serif", "system-ui", "sans-serif"],
        mono: ['"JetBrains Mono Variable"', "JetBrains Mono", "ui-monospace", "monospace"]
      },
      fontSize: {
        "2xs": ["0.6875rem", { lineHeight: "1rem" }]
      },
      borderRadius: {
        pill: "999px"
      },
      boxShadow: {
        pop: "var(--ff-shadow-pop)",
        glass: "var(--ff-shadow-glass)",
        window: "var(--ff-shadow-window)"
      },
      transitionTimingFunction: {
        calm: "cubic-bezier(0.22, 1, 0.36, 1)"
      },
      keyframes: {
        "ff-pulse": {
          "0%, 100%": { transform: "scale(1)", opacity: "1" },
          "50%": { transform: "scale(1.9)", opacity: "0" }
        },
        "ff-wave": {
          "0%, 100%": { transform: "scaleY(0.25)" },
          "50%": { transform: "scaleY(1)" }
        },
        "ff-shimmer": {
          "0%": { backgroundPosition: "-200% 0" },
          "100%": { backgroundPosition: "200% 0" }
        }
      },
      animation: {
        "ff-pulse": "ff-pulse 1.6s cubic-bezier(0.22, 1, 0.36, 1) infinite",
        "ff-pulse-slow": "ff-pulse 2.4s cubic-bezier(0.22, 1, 0.36, 1) infinite",
        "ff-wave": "ff-wave 0.9s ease-in-out infinite",
        "ff-shimmer": "ff-shimmer 2.2s linear infinite"
      }
    }
  },
  plugins: []
} satisfies Config;

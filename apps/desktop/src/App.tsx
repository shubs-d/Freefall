import { MotionConfig } from "framer-motion";
import { TooltipProvider } from "./components/ui/controls";
import { ShowcaseShell } from "./showcase/showcase-shell";

export function App() {
  return (
    <MotionConfig reducedMotion="user">
      <TooltipProvider delayDuration={250}>
        <ShowcaseShell />
      </TooltipProvider>
    </MotionConfig>
  );
}

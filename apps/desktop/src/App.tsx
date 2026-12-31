import { VoiceHud } from "./components/voice-hud";
import { MotionConfig } from "framer-motion";
import { TooltipProvider } from "./components/ui/controls";
import { ShowcaseShell } from "./showcase/showcase-shell";

export function App() {
  if (window.location.hash === "#voice-hud") return <VoiceHud />;
  return (
    <MotionConfig reducedMotion="user">
      <TooltipProvider delayDuration={250}>
        <ShowcaseShell />
      </TooltipProvider>
    </MotionConfig>
  );
}

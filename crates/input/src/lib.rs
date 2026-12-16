//! Input actuation abstraction with per-event [`ActuationGate`] checks and
//! smooth human-speed cursor trajectories.

use freefall_policy::{AuthorizedAction, MouseButton, ProposedAction};
use freefall_types::{ActuationGate, GateBlocked};
use std::time::Duration;

#[derive(Debug, thiserror::Error)]
pub enum InputError {
    #[error("actuation blocked: {0}")]
    Gate(#[from] GateBlocked),
    #[error("input backend error: {0}")]
    Backend(String),
}

/// Platform input backend trait (only safe to drive through [`HumanActuator`]).
pub trait InputBackend: Send + std::fmt::Debug {
    fn pointer_position(&self) -> Result<(i32, i32), InputError>;
    fn move_pointer(&mut self, x: i32, y: i32) -> Result<(), InputError>;
    fn mouse_button(&mut self, button: MouseButton, pressed: bool) -> Result<(), InputError>;
    fn scroll(&mut self, delta_x: i32, delta_y: i32) -> Result<(), InputError>;
    fn key_combo(&mut self, combo: &str) -> Result<(), InputError>;
    fn type_text_char(&mut self, ch: char) -> Result<(), InputError>;

    /// Paste long (> 48 chars) or non-ASCII text via clipboard and restore the user's
    /// previous clipboard contents (Section 4.4). Returns `Ok(true)` if handled via
    /// clipboard paste, or `Ok(false)` to fall back to character-by-character typing.
    fn paste_text_preserving_clipboard(
        &mut self,
        _text: &str,
        _in_terminal: bool,
    ) -> Result<bool, InputError> {
        Ok(false)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct MotionConfig {
    pub speed_px_per_sec: f64,
    pub step_interval: Duration,
    pub key_interval: Duration,
}

impl Default for MotionConfig {
    fn default() -> Self {
        Self {
            speed_px_per_sec: 1800.0,
            step_interval: Duration::from_millis(8),
            key_interval: Duration::from_millis(8),
        }
    }
}

/// Executes [`AuthorizedAction`]s against an [`InputBackend`], consulting
/// [`ActuationGate`] immediately before every single OS input step.
#[derive(Debug)]
pub struct HumanActuator<B: InputBackend> {
    backend: B,
    motion: MotionConfig,
}

impl<B: InputBackend> HumanActuator<B> {
    pub fn new(backend: B, motion: MotionConfig) -> Self {
        Self { backend, motion }
    }

    pub fn backend(&self) -> &B {
        &self.backend
    }

    pub fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }

    /// Execute an [`AuthorizedAction`], updating `on_cursor(x, y)` during pointer moves.
    pub async fn execute(
        &mut self,
        auth: &AuthorizedAction,
        gate: &ActuationGate,
        mut on_cursor: impl FnMut(f64, f64),
    ) -> Result<(), InputError> {
        let epoch = gate.begin_action()?;
        match auth.action() {
            ProposedAction::Move { x, y } => {
                self.move_smooth(*x, *y, gate, epoch, &mut on_cursor)
                    .await?;
            }
            ProposedAction::Click {
                x,
                y,
                button,
                clicks,
                ..
            } => {
                self.move_smooth(*x, *y, gate, epoch, &mut on_cursor)
                    .await?;
                for i in 0..*clicks {
                    {
                        let _p = gate.permit(epoch)?;
                        self.backend.mouse_button(*button, true)?;
                    }
                    tokio::time::sleep(Duration::from_millis(20)).await;
                    {
                        let _p = gate.permit(epoch)?;
                        self.backend.mouse_button(*button, false)?;
                    }
                    if i + 1 < *clicks {
                        tokio::time::sleep(Duration::from_millis(60)).await;
                    }
                }
            }
            ProposedAction::Drag {
                from_x,
                from_y,
                to_x,
                to_y,
                ..
            } => {
                self.move_smooth(*from_x, *from_y, gate, epoch, &mut on_cursor)
                    .await?;
                {
                    let _p = gate.permit(epoch)?;
                    self.backend.mouse_button(MouseButton::Left, true)?;
                }
                tokio::time::sleep(Duration::from_millis(30)).await;
                self.move_smooth(*to_x, *to_y, gate, epoch, &mut on_cursor)
                    .await?;
                {
                    let _p = gate.permit(epoch)?;
                    self.backend.mouse_button(MouseButton::Left, false)?;
                }
            }
            ProposedAction::Scroll {
                x,
                y,
                delta_x,
                delta_y,
            } => {
                self.move_smooth(*x, *y, gate, epoch, &mut on_cursor)
                    .await?;
                let _p = gate.permit(epoch)?;
                self.backend.scroll(*delta_x, *delta_y)?;
            }
            ProposedAction::TypeText { text } => {
                let needs_paste = text.chars().count() > 48 || !text.is_ascii();
                let pasted = if needs_paste {
                    let _p = gate.permit(epoch)?;
                    self.backend.paste_text_preserving_clipboard(text, false)?
                } else {
                    false
                };
                if !pasted {
                    for ch in text.chars() {
                        {
                            let _p = gate.permit(epoch)?;
                            self.backend.type_text_char(ch)?;
                        }
                        if !self.motion.key_interval.is_zero() {
                            tokio::time::sleep(self.motion.key_interval).await;
                        }
                    }
                }
            }
            ProposedAction::PressKey { combo } => {
                let _p = gate.permit(epoch)?;
                self.backend.key_combo(combo)?;
            }
            ProposedAction::Wait { ms } => {
                tokio::time::sleep(Duration::from_millis(*ms)).await;
            }
            ProposedAction::Zoom { .. }
            | ProposedAction::ReadScreen
            | ProposedAction::OpenApp { .. }
            | ProposedAction::FocusWindow { .. }
            | ProposedAction::RememberAppNote { .. }
            | ProposedAction::WebFetch { .. }
            | ProposedAction::Annotate { .. }
            | ProposedAction::Say { .. }
            | ProposedAction::AskUser { .. }
            | ProposedAction::Done { .. }
            | ProposedAction::Fail { .. } => {}
        }
        Ok(())
    }

    async fn move_smooth(
        &mut self,
        tx: f64,
        ty: f64,
        gate: &ActuationGate,
        epoch: u64,
        on_cursor: &mut impl FnMut(f64, f64),
    ) -> Result<(), InputError> {
        let (sx, sy) = self.backend.pointer_position()?;
        let (sx, sy) = (f64::from(sx), f64::from(sy));
        let dist = ((tx - sx).powi(2) + (ty - sy).powi(2)).sqrt();
        let step_ms = self.motion.step_interval.as_secs_f64().max(0.001);
        let duration_secs = (dist / self.motion.speed_px_per_sec.max(100.0)).clamp(0.01, 1.2);
        let steps = ((duration_secs / step_ms).round() as usize).clamp(1, 60);

        for i in 1..=steps {
            let t = i as f64 / steps as f64;
            // Smoothstep easing so the cursor decelerates cleanly onto the target.
            let ease = t * t * (3.0 - 2.0 * t);
            let cx = sx + (tx - sx) * ease;
            let cy = sy + (ty - sy) * ease;
            on_cursor(cx, cy);
            {
                let _p = gate.permit(epoch)?;
                self.backend
                    .move_pointer(cx.round() as i32, cy.round() as i32)?;
            }
            if i < steps && !self.motion.step_interval.is_zero() {
                tokio::time::sleep(self.motion.step_interval).await;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use freefall_policy::{ActionContext, PolicyEngine, PolicyOutcome};
    use std::sync::Arc;

    #[derive(Debug, Default)]
    struct MockBackend {
        pos: (i32, i32),
        moves: Vec<(i32, i32)>,
        clicks: Vec<(MouseButton, bool)>,
        typed: String,
    }

    impl InputBackend for MockBackend {
        fn pointer_position(&self) -> Result<(i32, i32), InputError> {
            Ok(self.pos)
        }
        fn move_pointer(&mut self, x: i32, y: i32) -> Result<(), InputError> {
            self.pos = (x, y);
            self.moves.push((x, y));
            Ok(())
        }
        fn mouse_button(&mut self, button: MouseButton, pressed: bool) -> Result<(), InputError> {
            self.clicks.push((button, pressed));
            Ok(())
        }
        fn scroll(&mut self, _dx: i32, _dy: i32) -> Result<(), InputError> {
            Ok(())
        }
        fn key_combo(&mut self, _combo: &str) -> Result<(), InputError> {
            Ok(())
        }
        fn type_text_char(&mut self, ch: char) -> Result<(), InputError> {
            self.typed.push(ch);
            Ok(())
        }
    }

    fn allow(action: ProposedAction) -> AuthorizedAction {
        let PolicyOutcome::Allow(auth) =
            PolicyEngine::new().evaluate(action, &ActionContext::default())
        else {
            panic!("expected Allow");
        };
        auth
    }

    #[tokio::test]
    async fn smooth_click_reaches_target_and_pausing_gate_aborts_immediately() {
        let gate = Arc::new(ActuationGate::new());
        let mut act = HumanActuator::new(
            MockBackend::default(),
            MotionConfig {
                speed_px_per_sec: 5000.0,
                step_interval: Duration::from_millis(1),
                key_interval: Duration::from_millis(1),
            },
        );
        let auth = allow(ProposedAction::Click {
            x: 300.0,
            y: 200.0,
            button: MouseButton::Left,
            clicks: 1,
            target_label: None,
            element_id: None,
        });
        let mut trail = Vec::new();
        act.execute(&auth, &gate, |x, y| trail.push((x, y)))
            .await
            .expect("click ok");

        assert_eq!(act.backend().pos, (300, 200));
        assert_eq!(
            act.backend().clicks,
            vec![(MouseButton::Left, true), (MouseButton::Left, false)]
        );
        assert!(!trail.is_empty());

        // Pausing the gate prevents typing from emitting even 1 char.
        gate.pause();
        let type_auth = allow(ProposedAction::TypeText {
            text: "hello".into(),
        });
        let err = act
            .execute(&type_auth, &gate, |_, _| {})
            .await
            .expect_err("paused");
        assert!(matches!(err, InputError::Gate(GateBlocked::Paused)));
        assert!(act.backend().typed.is_empty());
    }
}

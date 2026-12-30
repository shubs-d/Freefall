//! Exact Hyprland commands with local verification. Only fixed launch commands are dispatched.
use crate::ProviderArg;
use crate::agent::{AgentOptions, RuntimeCtx, StepTiming};
use crate::run::{BackendArg, RunArgs};
use freefall_core::SessionBudgetTracker;
use freefall_platform_linux::events::WindowEvents;
use freefall_platform_linux::{HyprlandIntrospector, wayland::WaylandTakeoverMonitor};
use freefall_policy::{ActionContext, PolicyEngine, PolicyOutcome, ProposedAction};
use freefall_types::{
    ActionId, ActionRef, EventKind, GateState, Outcome, RiskClass, StopReason, Verdict,
};
use serde::Deserialize;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Intent {
    Workspace(u8),
    Focus(String),
    Launch(&'static str),
    CurrentWorkspace,
    CurrentWindow,
}

fn parse(text: &str) -> Option<Intent> {
    let lower = text
        .trim()
        .trim_end_matches(['.', '!'])
        .to_ascii_lowercase();
    let words = lower.split_whitespace().collect::<Vec<_>>();
    match words.as_slice() {
        ["workspace", n] | ["switch", "to", "workspace", n] | ["switch", "workspace", n] => {
            let spoken = [
                "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
            ];
            let n = if n.len() <= 2 && n.bytes().all(|b| b.is_ascii_digit()) {
                n.parse().ok()?
            } else {
                spoken.iter().position(|word| word == n)? as u8 + 1
            };
            (1..=10).contains(&n).then_some(Intent::Workspace(n))
        }
        ["focus", app] | ["focus", "window", app]
            if app.len() <= 96
                && app
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)) =>
        {
            Some(Intent::Focus(app.to_string()))
        }
        ["open" | "launch", "my" | "the" | "a", "terminal"] | ["open" | "launch", "terminal"] => {
            Some(Intent::Launch("terminal"))
        }
        ["open" | "launch", "my" | "the" | "a", "browser"] | ["open" | "launch", "browser"] => {
            Some(Intent::Launch("browser"))
        }
        ["open" | "launch", "files"] | ["open" | "launch", "file", "manager"] => {
            Some(Intent::Launch("files"))
        }
        ["current", "workspace"] => Some(Intent::CurrentWorkspace),
        ["active", "window"] => Some(Intent::CurrentWindow),
        _ => None,
    }
}

pub(crate) fn route(args: &RunArgs, local_only: bool) -> Option<Intent> {
    if args.guide
        || args.dry_run
        || args.sandbox_xvfb
        || args.display.is_some()
        || matches!(args.backend, BackendArg::X11)
        || args.fixture.is_some()
        || (!local_only && matches!(args.provider, None | Some(ProviderArg::Fake)))
        || !HyprlandIntrospector::is_available()
        || std::env::var_os("WAYLAND_DISPLAY").is_none()
    {
        return None;
    }
    parse(&args.prompt)
}

#[derive(Default, Deserialize, Debug)]
#[serde(default)]
pub(crate) struct Window {
    pub(crate) address: String,
    pub(crate) pid: u32,
    #[serde(rename = "focusHistoryID")]
    history: Option<i32>,
    mapped: bool,
    hidden: bool,
    pub(crate) class: String,
    pub(crate) title: String,
}
pub(crate) fn active(wm: &HyprlandIntrospector) -> Result<Window, String> {
    let raw = wm
        .command(&["activewindow", "-j"])
        .ok_or("cannot read foreground window")?;
    serde_json::from_str(&raw).map_err(|e| e.to_string())
}
fn workspace(wm: &HyprlandIntrospector) -> Result<i64, String> {
    let raw = wm
        .command(&["activeworkspace", "-j"])
        .ok_or("cannot read workspace")?;
    serde_json::from_str::<serde_json::Value>(&raw)
        .ok()
        .and_then(|v| v["id"].as_i64())
        .ok_or("missing workspace ID".into())
}
/// Only the desktop command bar may fall back to the previously focused browser.
/// Keep the chosen window pinned while the viewer is open.
pub(crate) fn return_browser(wm: &HyprlandIntrospector, source: &Window) -> Result<Window, String> {
    let foreground_browser = matches_launch("browser", &source.class);
    if !foreground_browser && source.pid != std::process::id() {
        return Err("Open Freefall from the browser you want to return to".into());
    }
    let mut browsers = clients(wm)?.into_iter().filter(|w| {
        w.mapped
            && !w.hidden
            && matches_launch("browser", &w.class)
            && (!foreground_browser || (w.address == source.address && w.pid == source.pid))
    });
    let first = browsers
        .next()
        .ok_or("Open a browser before starting the preview")?;
    let target = if let Some(second) = browsers.next() {
        let mut previous = [first, second]
            .into_iter()
            .chain(browsers)
            .filter(|w| w.history == Some(1));
        let previous_window = previous
            .next()
            .ok_or("Focus the intended browser immediately before Freefall")?;
        if previous.next().is_some() {
            return Err("Ambiguous browser focus history".into());
        }
        previous_window
    } else {
        first
    };
    validate_address(&target)?;
    Ok(target)
}

pub(crate) fn refresh_browser(
    wm: &HyprlandIntrospector,
    target: &Window,
) -> Result<Window, String> {
    clients(wm)?
        .into_iter()
        .find(|w| {
            w.address == target.address
                && w.pid == target.pid
                && w.class == target.class
                && w.mapped
                && !w.hidden
        })
        .ok_or_else(|| "The original browser window is no longer available".into())
}

fn clients(wm: &HyprlandIntrospector) -> Result<Vec<Window>, String> {
    let raw = wm
        .command(&["clients", "-j"])
        .ok_or("cannot list clients")?;
    serde_json::from_str(&raw).map_err(|e| e.to_string())
}

fn resolve(wm: &HyprlandIntrospector, class: &str) -> Result<Window, String> {
    let mut matches = clients(wm)?
        .into_iter()
        .filter(|w| w.class.eq_ignore_ascii_case(class));
    let target = matches.next().ok_or("no exact window class match")?;
    if matches.next().is_some() {
        return Err("ambiguous window class".into());
    }
    validate_address(&target)?;
    Ok(target)
}
fn validate_address(target: &Window) -> Result<(), String> {
    if !target
        .address
        .strip_prefix("0x")
        .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err("invalid window address".into());
    }
    Ok(())
}
pub(crate) fn dispatch_focus(wm: &HyprlandIntrospector, target: &Window) -> Result<(), String> {
    validate_address(target)?;
    let dispatch = format!(
        r#"hl.dsp.focus({{ window = "address:{}" }})"#,
        target.address
    );
    wm.command(&["dispatch", &dispatch])
        .ok_or("compositor rejected focus")?;
    Ok(())
}

/// Focus by a unique class, never a model-controlled regular expression.
pub(crate) fn focus_checked(
    target: &str,
    opts: &AgentOptions,
    rt: &RuntimeCtx,
    action: &ActionRef,
    source: &freefall_capture::ActiveWindowInfo,
) -> Result<String, String> {
    let epoch = rt.gate.begin_action().map_err(|e| e.to_string())?;
    let wm = HyprlandIntrospector::new();
    let window = resolve(&wm, target)?;
    check(
        &PolicyEngine::with_rules(opts.policy_rules.clone()),
        ProposedAction::FocusWindow {
            target: target.to_string(),
        },
        &context(&window),
        action,
        rt,
        opts,
    )?;
    if source.window_id.as_deref() != Some(active(&wm)?.address.as_str()) {
        return Err("source window changed".into());
    }
    {
        let _permit = rt.gate.permit(epoch).map_err(|e| e.to_string())?;
        dispatch_focus(&wm, &window)?;
    }
    if active(&wm)?.address != window.address {
        return Err("focus could not be verified".into());
    }
    Ok(format!("verified focus on {}", window.class))
}

pub(crate) fn matches_launch(category: &str, class: &str) -> bool {
    let class = class.to_ascii_lowercase();
    let candidates: &[&str] = match category {
        "terminal" => &[
            "alacritty",
            "kitty",
            "foot",
            "wezterm",
            "org.wezfurlong.wezterm",
            "com.mitchellh.ghostty",
            "ghostty",
        ],
        "browser" => &[
            "firefox",
            "chromium",
            "google-chrome",
            "brave-browser",
            "zen",
            "librewolf",
        ],
        "files" => &["org.gnome.nautilus", "nautilus"],
        _ => &[],
    };
    candidates.contains(&class.as_str())
}
pub(crate) fn context(w: &Window) -> ActionContext {
    ActionContext {
        focused_app: Some(w.class.clone()),
        focused_title: Some(w.title.clone()),
        ..Default::default()
    }
}

pub(crate) fn check(
    policy: &PolicyEngine,
    action: ProposedAction,
    ctx: &ActionContext,
    r: &ActionRef,
    rt: &RuntimeCtx,
    opts: &AgentOptions,
) -> Result<(), String> {
    let decision = policy.evaluate(action, ctx);
    let (risk, verdict, reason) = match &decision {
        PolicyOutcome::Allow(a) => (a.risk(), Verdict::Allow, a.reason().to_string()),
        PolicyOutcome::NeedsConfirmation(p) => (p.risk, Verdict::Confirm, p.reason.clone()),
        PolicyOutcome::HandOff { reason } => {
            (RiskClass::Forbidden, Verdict::HandOff, reason.clone())
        }
        PolicyOutcome::Deny { reason } => (RiskClass::Forbidden, Verdict::Deny, reason.clone()),
    };
    rt.bus.publish(
        rt.session,
        EventKind::PolicyDecision {
            action: r.clone(),
            risk,
            verdict,
            reason: reason.clone(),
        },
    );
    match decision {
        PolicyOutcome::Allow(_) => Ok(()),
        PolicyOutcome::NeedsConfirmation(pending) => {
            let approved =
                opts.auto_approve_sensitive || crate::agent::prompt_confirm(&reason, &r.summary);
            pending.approve(approved).map(|_| ()).ok_or(reason)
        }
        _ => Err(reason),
    }
}

fn execute(
    intent: &Intent,
    opts: &AgentOptions,
    rt: &RuntimeCtx,
    start: Instant,
) -> Result<String, String> {
    let wm = HyprlandIntrospector::new();
    let epoch = rt.gate.epoch();
    let budget = SessionBudgetTracker::new(opts.budget.clone(), start);
    if opts.max_steps == 0 {
        return Err("step budget exhausted".into());
    }
    budget.check(Instant::now()).map_err(|e| e.to_string())?;
    if matches!(intent, Intent::CurrentWorkspace) {
        return Ok(format!("Workspace {}", workspace(&wm)?));
    }
    let source = active(&wm)?;
    if matches!(intent, Intent::CurrentWindow) {
        return Ok(format!("Active window class: {}", source.class));
    }
    let mut ctx = context(&source);
    ctx.focused_is_password_field =
        freefall_platform_linux::a11y::snapshot_for_window(64, Some(&source.title))
            .iter()
            .any(|n| n.focused && n.is_password);
    let policy = PolicyEngine::with_rules(opts.policy_rules.clone());
    let target = if let Intent::Focus(class) = intent {
        Some(resolve(&wm, class)?)
    } else {
        None
    };
    let proposal = match intent {
        Intent::Workspace(n) => ProposedAction::PressKey {
            combo: format!("Super+{}", n % 10),
        },
        Intent::Focus(target) => ProposedAction::FocusWindow {
            target: target.clone(),
        },
        Intent::Launch(app) => ProposedAction::OpenApp {
            app: app.to_string(),
        },
        _ => unreachable!(),
    };
    let action = ActionRef {
        id: ActionId::new(),
        tool: "local_desktop".into(),
        summary: format!("{intent:?}"),
        frame: None,
    };
    if let Some(target) = &target {
        check(
            &policy,
            proposal.clone(),
            &context(target),
            &action,
            rt,
            opts,
        )?;
    }
    if let Intent::Launch(category) = intent {
        let dest = ActionContext {
            focused_app: Some(category.to_string()),
            ..Default::default()
        };
        check(
            &policy,
            ProposedAction::FocusWindow {
                target: category.to_string(),
            },
            &dest,
            &action,
            rt,
            opts,
        )?;
    }
    check(&policy, proposal, &ctx, &action, rt, opts)?;
    let now = active(&wm)?;
    if now.address != source.address || now.title != source.title {
        return Err("foreground changed before dispatch".into());
    }
    budget.check(Instant::now()).map_err(|e| e.to_string())?;
    rt.bus.publish(
        rt.session,
        EventKind::ActionStarted {
            action: action.clone(),
        },
    );
    let mut events = WindowEvents::subscribe();
    let result: Result<String, String> = (|| {
        {
            let _permit = rt.gate.permit(epoch).map_err(|e| e.to_string())?;
            // Hyprland's Lua dispatcher only receives validated integers, compositor
            // addresses or constant command strings. Never interpolate user text.
            match intent {
                Intent::Workspace(n) => {
                    wm.command(&["dispatch", &format!("hl.dsp.focus({{ workspace = {n} }})")])
                        .ok_or("workspace dispatch failed")?;
                }
                Intent::Focus(_) => {
                    dispatch_focus(&wm, target.as_ref().ok_or("missing focus target")?)?
                }
                Intent::Launch(app) => {
                    let command = match *app {
                        "terminal" => "xdg-terminal-exec",
                        "browser" => "omarchy-launch-browser",
                        "files" => "nautilus --new-window",
                        _ => return Err("unknown launcher".into()),
                    };
                    wm.command(&["dispatch", &format!(r#"hl.dsp.exec_cmd("{command}")"#)])
                        .ok_or("launch dispatch failed")?;
                }
                _ => unreachable!(),
            };
        }
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if rt.gate.state() != GateState::Running || rt.gate.epoch() != epoch {
                return Err("interrupted".into());
            }
            budget.check(Instant::now()).map_err(|e| e.to_string())?;
            let verified = match intent {
                Intent::Workspace(n) => workspace(&wm)? == i64::from(*n),
                Intent::Focus(_) => {
                    active(&wm)?.address == target.as_ref().ok_or("missing focus target")?.address
                }
                Intent::Launch(app) => {
                    let w = active(&wm)?;
                    !w.address.is_empty()
                        && w.address != source.address
                        && matches_launch(app, &w.class)
                }
                _ => false,
            };
            if verified {
                return Ok(format!("Verified {intent:?}"));
            }
            WindowEvents::wait(&mut events, Duration::from_millis(30));
        }
        Err("dispatch sent but target state was not verified".into())
    })();
    rt.bus.publish(
        rt.session,
        match &result {
            Ok(_) => EventKind::ActionFinished {
                action,
                duration_ms: start.elapsed().as_millis() as u64,
            },
            Err(error) => EventKind::ActionFailed {
                action,
                error: error.clone(),
            },
        },
    );
    result
}

pub(crate) fn run(
    intent: Intent,
    opts: &AgentOptions,
    rt: &RuntimeCtx,
) -> (Outcome, Vec<StepTiming>) {
    let start = Instant::now();
    let res = if matches!(intent, Intent::CurrentWorkspace | Intent::CurrentWindow) {
        execute(&intent, opts, rt, start)
    } else {
        WaylandTakeoverMonitor::start(rt.gate.clone(), rt.bus.clone(), rt.session)
            .and_then(|_monitor| execute(&intent, opts, rt, start))
    };
    let outcome = match res {
        _ if rt.gate.state() != GateState::Running => Outcome::Stopped(StopReason::UserCommand),
        Ok(msg) => Outcome::Done(msg),
        Err(msg) => Outcome::Failed(msg),
    };
    (
        outcome,
        vec![StepTiming {
            step: 1,
            total_ms: start.elapsed().as_millis() as u64,
            ..Default::default()
        }],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_commands_only() {
        assert_eq!(
            parse("  Switch to WORKSPACE 3 "),
            Some(Intent::Workspace(3))
        );
        assert_eq!(parse("open terminal"), Some(Intent::Launch("terminal")));
        assert_eq!(parse("Open my browser."), Some(Intent::Launch("browser")));
        assert_eq!(
            parse("Switch to workspace three."),
            Some(Intent::Workspace(3))
        );
        assert_eq!(parse("Switch to workspace free."), None);
        assert_eq!(
            parse("focus org.gnome.Nautilus"),
            Some(Intent::Focus("org.gnome.nautilus".into()))
        );
        for text in [
            "don't open terminal",
            "workspace 0",
            "workspace 11",
            "open terminal and run",
            "how to open browser",
            "focus foo;bar",
            "focus .*",
            "close window",
            "switch to the presentation workspace",
        ] {
            assert_eq!(parse(text), None, "{text}");
        }
    }
}

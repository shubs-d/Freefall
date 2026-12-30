//! Opt-in, one-turn workflows. No desktop or file contents enter the planner.
use crate::{
    agent::{AgentOptions, RuntimeCtx, StepTiming, next_event},
    local,
};
use freefall_core::SessionBudgetTracker;
use freefall_platform_linux::events::WindowEvents;
use freefall_platform_linux::{HyprlandIntrospector, wayland::WaylandTakeoverMonitor};
use freefall_policy::{ActionContext, PolicyEngine, ProposedAction};
use freefall_providers::{ChatRequest, Message, Provider, ToolSpec};
use freefall_types::{
    ActionId, ActionRef, EventKind, FinishReason, GateState, Outcome, ProviderEvent, StopReason,
    TurnId,
};
use serde::Deserialize;
use serde_json::json;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

fn request(goal: &str) -> ChatRequest {
    let tool = |name: &str, description: &str, fields: &[&str]| {
        let mut properties = json!({});
        for f in fields {
            properties[*f] =
                json!({"type":if matches!(*f,"width"|"height"){"integer"}else{"string"}});
        }
        ToolSpec {
            name: name.into(),
            description: description.into(),
            parameters: json!({"type":"object","properties":properties,"required":fields}),
        }
    };
    ChatRequest{system_prompt:"Choose exactly one tool for an explicit supported request. Use literal names, text, dimensions and URLs from the request. If unclear, incomplete, negated or unsupported, explain without calling a tool.".into(),messages:vec![Message::user_text(goal)],tools:vec![
 tool("browse","Open an HTTP or HTTPS URL in Chromium",&["url"]),
 tool("save_text","Create a plain .txt document",&["file","text"]),
 tool("organize","Move a file into a folder under a new filename",&["source","folder","filename"]),
 tool("photo","Center crop to aspect ratio, resize and export PNG or JPEG",&["source","output","width","height"]),
 tool("remove_background","Remove a uniform edge-connected background from an image and save a transparent PNG",&["source","output"]),
 tool("preview_return","Show a text document in a viewer then return focus to the current browser",&["file"])
 ],max_tokens:1024}
}
#[derive(Deserialize, Debug)]
#[serde(
    tag = "tool",
    content = "args",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub(crate) enum Plan {
    Browse {
        url: String,
    },
    SaveText {
        file: String,
        text: String,
    },
    Organize {
        source: String,
        folder: String,
        filename: String,
    },
    Photo {
        source: String,
        output: String,
        width: u32,
        height: u32,
    },
    #[serde(skip)]
    Selected {
        path: PathBuf,
    },
    #[serde(skip)]
    Segment {
        source: String,
        output: String,
    },
    RemoveBackground {
        source: String,
        output: String,
    },
    PreviewReturn {
        file: String,
    },
}
impl Plan {
    fn action(&self) -> (&'static str, &'static str) {
        match self {
            Self::Browse { .. } => ("browse", "Opening Chromium"),
            Self::SaveText { .. } => ("save_text", "Saving text document"),
            Self::Organize { .. } => ("organize", "Moving and renaming file"),
            Self::Photo { .. } => ("photo", "Cropping and exporting image"),
            Self::Selected { .. } | Self::Segment { .. } => {
                ("segment", "Removing background locally on GPU")
            }
            Self::RemoveBackground { .. } => (
                "remove_background",
                "Removing solid background with ImageMagick",
            ),
            Self::PreviewReturn { .. } => ("preview_return", "Opening document preview"),
        }
    }
}

fn progress(rt: &RuntimeCtx, text: &str) {
    rt.bus.publish(
        rt.session,
        EventKind::Narration {
            text: text.to_owned(),
        },
    );
}

fn literal(goal: &str, s: &str) -> bool {
    goal.match_indices(s).any(|(i, _)| {
        let boundary = |c: char| !c.is_alphanumeric() && !"_-/".contains(c);
        goal[..i].chars().next_back().is_none_or(boundary)
            && goal[i + s.len()..].chars().next().is_none_or(boundary)
    })
}
fn validate(p: &Plan, goal: &str) -> Result<()> {
    let name = |s: &str| {
        s.len() <= 128
            && !s.is_empty()
            && s.trim() == s
            && !s.starts_with(['.', '-'])
            && s.chars().all(|c| c.is_alphanumeric() || " ._-".contains(c))
            && literal(goal, s)
    };
    let picture = |s: &str| {
        name(s)
            && matches!(
                Path::new(s)
                    .extension()
                    .and_then(|x| x.to_str())
                    .map(str::to_ascii_lowercase)
                    .as_deref(),
                Some("jpg" | "jpeg" | "png")
            )
    };
    let valid = match p {
        Plan::Selected { path } => path.is_absolute() && path.file_name().is_some(),
        Plan::Browse { url } => {
            let u = url::Url::parse(url)?;
            matches!(u.scheme(), "http" | "https")
                && u.username().is_empty()
                && u.password().is_none()
                && goal
                    .split_whitespace()
                    .any(|w| w.trim_matches(['"', '\'', '.', ',', '!', '(', ')']) == url)
        }
        Plan::SaveText { file, text } => {
            name(file)
                && file.ends_with(".txt")
                && !text.is_empty()
                && goal.contains(text)
                && !text.contains('\0')
        }
        Plan::Organize {
            source,
            folder,
            filename,
        } => {
            name(source)
                && name(folder)
                && name(filename)
                && Path::new(source).extension() == Path::new(filename).extension()
                && goal.find(source) < goal.find(filename)
        }
        Plan::Photo {
            source,
            output,
            width,
            height,
        } => {
            picture(source)
                && picture(output)
                && source != output
                && [width, height]
                    .iter()
                    .all(|n| (1..=4096).contains(*n) && goal.contains(&n.to_string()))
        }
        Plan::Segment { source, output } | Plan::RemoveBackground { source, output } => {
            picture(source)
                && picture(output)
                && output.ends_with(".png")
                && source != output
                && goal.to_ascii_lowercase().contains("background")
        }
        Plan::PreviewReturn { file } => name(file) && file.ends_with(".txt"),
    };
    if !valid {
        return Err("Unsupported or missing literal workflow arguments".into());
    }
    Ok(())
}
fn input(path: &Path) -> Result<()> {
    let m = path.symlink_metadata()?;
    if !m.is_file() || m.len() > 64 * 1024 * 1024 {
        return Err("Expected regular input up to 64 MiB".into());
    }
    Ok(())
}
fn decode_image(src: &Path) -> Result<image::DynamicImage> {
    let mut reader = image::ImageReader::open(src)?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(256 << 20);
    reader.limits(limits);
    let img = reader.decode()?;
    Ok(img)
}
fn files(plan: &Plan, root: &Path, rt: &RuntimeCtx, epoch: u64) -> Result<String> {
    fs::create_dir_all(root)?;
    if !root.symlink_metadata()?.is_dir() {
        return Err("Invalid workflow directory".into());
    }
    let (tmp, out) = match plan {
        Plan::SaveText { file, text } => {
            let mut tmp = tempfile::NamedTempFile::new_in(root)?;
            tmp.write_all(text.as_bytes())?;
            (tmp, root.join(file))
        }
        Plan::Segment { .. } | Plan::Selected { .. } => {
            let (src, out) = match plan {
                Plan::Selected { path } => {
                    let stem = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .ok_or("Invalid photo name")?;
                    (
                        path.clone(),
                        path.with_file_name(format!("{stem}-cutout.png")),
                    )
                }
                Plan::Segment { source, output } => (root.join(source), root.join(output)),
                _ => unreachable!(),
            };
            if out.try_exists()? {
                return Err(format!(
                    "{} already exists. Rename it to keep both copies.",
                    out.display()
                )
                .into());
            }
            input(&src)?;
            let mut image = decode_image(&src)?.into_rgba8();
            let (w, h) = image.dimensions();
            if u64::from(w) * u64::from(h) > 16_000_000 {
                return Err("Maximum photo size is 16 MP".into());
            }
            let dir = root
                .parent()
                .ok_or("missing data directory")?
                .join("cutout-env");
            let lock = fs::File::open(&dir).map_err(|_| "Run scripts/install-cutout.sh first")?;
            lock.try_lock().map_err(|_| "GPU cutout already running")?;
            let small =
                image::imageops::resize(&image, 320, 320, image::imageops::FilterType::Triangle);
            let mut child = Command::new("timeout")
                .args(["-k", "1", "15"])
                .arg(dir.join("bin/python"))
                .args(["-I", "-c", include_str!("segment.py")])
                .current_dir(&dir)
                .env("OMP_NUM_THREADS", "1")
                .env("OPENBLAS_NUM_THREADS", "1")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()?;
            let sent = child
                .stdin
                .take()
                .ok_or("missing GPU input")?
                .write_all(small.as_raw());
            let result = child.wait_with_output()?;
            if !result.status.success() {
                return Err(
                    "Local Vulkan segmentation failed. Check GPU and cutout installation.".into(),
                );
            }
            sent?;
            let mask = image::GrayImage::from_raw(320, 320, result.stdout).ok_or("Invalid mask")?;
            if !mask.as_raw().iter().any(|a| *a > 200) || !mask.as_raw().iter().any(|a| *a < 55) {
                return Err("No distinct subject detected".into());
            }
            let mask = image::imageops::resize(&mask, w, h, image::imageops::FilterType::Triangle);
            for (pixel, alpha) in image.pixels_mut().zip(mask.pixels()) {
                pixel[3] = ((pixel[3] as u16 * alpha[0] as u16) / 255) as u8;
            }
            let mut tmp =
                tempfile::NamedTempFile::new_in(out.parent().ok_or("Invalid photo directory")?)?;
            image.write_to(tmp.as_file_mut(), image::ImageFormat::Png)?;
            (tmp, out)
        }
        Plan::RemoveBackground { source, output } => {
            let src = root.join(source);
            input(&src)?;
            let image = decode_image(&src)?.to_rgba8();
            let (w, h) = image.dimensions();
            if w < 2 || h < 2 || u64::from(w) * u64::from(h) > 16000000 {
                return Err("Expected a 2x2 to 16 megapixel image".into());
            }
            let reference = image.get_pixel(0, 0);
            if reference[3] != 255
                || [(w - 1, 0), (0, h - 1), (w - 1, h - 1)]
                    .iter()
                    .any(|&(x, y)| {
                        let corner = image.get_pixel(x, y);
                        corner[3] != 255
                            || corner.0[..3]
                                .iter()
                                .zip(reference.0)
                                .any(|(a, b)| a.abs_diff(b) > 20)
                    })
            {
                return Err(
                    "This tool needs a solid background with matching opaque corners".into(),
                );
            }
            // Feed decoded pixels only. No file paths or user-controlled ImageMagick options.
            let tmp = tempfile::NamedTempFile::new_in(root)?;
            let mut child = Command::new("magick")
                .args([
                    "-size",
                    &format!("{w}x{h}"),
                    "-depth",
                    "8",
                    "rgba:-",
                    "-alpha",
                    "set",
                    "-fuzz",
                    "7%",
                    "-fill",
                    "none",
                    "-draw",
                    "alpha 0,0 floodfill",
                    "png32:-",
                ])
                .stdin(Stdio::piped())
                .stdout(tmp.reopen()?)
                .stderr(Stdio::null())
                .spawn()?;
            let written = child
                .stdin
                .take()
                .ok_or("missing ImageMagick input")?
                .write_all(image.as_raw());
            let status = child.wait()?;
            written?;
            if !status.success() {
                return Err("ImageMagick failed to export PNG".into());
            }
            let result = image::load_from_memory_with_format(
                &fs::read(tmp.path())?,
                image::ImageFormat::Png,
            )?
            .into_rgba8();
            if result.dimensions() != (w, h)
                || result.get_pixel(0, 0)[3] != 0
                || !result.pixels().any(|p| p[3] == 255)
            {
                return Err("No distinct foreground detected".into());
            }
            (tmp, root.join(output))
        }
        Plan::Photo {
            source,
            output,
            width,
            height,
        } => {
            let mut tmp = tempfile::NamedTempFile::new_in(root)?;
            let src = root.join(source);
            input(&src)?;
            let img = decode_image(&src)?;
            let (w, h) = (img.width(), img.height());
            let cw = w.min((h * width / height).max(1));
            let ch = h.min((w * height / width).max(1));
            let scaled = img
                .crop_imm((w - cw) / 2, (h - ch) / 2, cw, ch)
                .resize_exact(*width, *height, image::imageops::FilterType::Triangle);
            let fmt = image::ImageFormat::from_path(output)?;
            if fmt == image::ImageFormat::Jpeg {
                scaled.to_rgb8().write_to(&mut tmp, fmt)?
            } else {
                scaled.write_to(&mut tmp, fmt)?
            }
            (tmp, root.join(output))
        }
        Plan::Organize {
            source,
            folder,
            filename,
        } => {
            use rustix::fs::{Mode, OFlags, RenameFlags, openat, renameat_with};
            let src = root.join(source);
            input(&src)?;
            let _permit = rt.gate.permit(epoch)?;
            let dir = root.join(folder);
            match fs::create_dir(&dir) {
                Ok(()) => (),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
                Err(e) => return Err(e.into()),
            }
            let base = fs::File::open(root)?;
            let dest = openat(
                &base,
                folder.as_str(),
                OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::RDONLY,
                Mode::empty(),
            )?;
            renameat_with(
                &base,
                source.as_str(),
                dest,
                filename.as_str(),
                RenameFlags::NOREPLACE,
            )?;
            return Ok(format!("Moved to {}", dir.join(filename).display()));
        }
        _ => return Err("Expected a file operation".into()),
    };
    let _permit = rt.gate.permit(epoch)?;
    tmp.persist_noclobber(&out)?;
    Ok(format!("Saved {}", out.display()))
}
fn launch(mut cmd: Command) -> Result<u32> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let pid = child.id();
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(pid)
}
fn wait_window(
    events: &mut Option<WindowEvents>,
    wm: &HyprlandIntrospector,
    rt: &RuntimeCtx,
    epoch: u64,
    ok: impl Fn(&local::Window) -> bool,
) -> Result<local::Window> {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(6) {
        rt.gate.permit(epoch).map(drop)?;
        let w = local::active(wm)?;
        if !w.address.is_empty() && ok(&w) {
            return Ok(w);
        }
        WindowEvents::wait(events, Duration::from_millis(40));
    }
    Err("Window activation unverified".into())
}
fn execute(
    plan: &Plan,
    root: &Path,
    opts: &AgentOptions,
    rt: &RuntimeCtx,
    epoch: u64,
    action: &ActionRef,
    budget: &mut SessionBudgetTracker,
) -> Result<String> {
    let wm = HyprlandIntrospector::new();
    let source = local::active(&wm)?;
    let mut ctx = local::context(&source);
    ctx.focused_is_password_field =
        freefall_platform_linux::a11y::snapshot_for_window(64, Some(&source.title))
            .iter()
            .any(|n| n.focused && n.is_password);
    let policy = PolicyEngine::with_rules(opts.policy_rules.clone());
    let check = |p, c: &ActionContext| local::check(&policy, p, c, action, rt, opts);
    let check_browser = |w: &local::Window| {
        check(
            ProposedAction::FocusWindow {
                target: w.class.clone(),
            },
            &local::context(w),
        )
    };
    let mut browser = None;
    let cmd = match plan {
        Plan::Browse { url } => {
            let mut c = Command::new("chromium");
            c.args(["--new-window", url]);
            c
        }
        Plan::PreviewReturn { file } => {
            let target = local::return_browser(&wm, &source)?;
            check_browser(&target)?;
            browser = Some(target);
            let path = root.join(file);
            if !root.symlink_metadata()?.is_dir() {
                return Err("Invalid workflow directory".into());
            }
            input(&path)?;
            let mut c = Command::new("zenity");
            c.args(["--text-info", "--title", file, "--filename"])
                .arg(path);
            c
        }
        _ => {
            check(
                ProposedAction::WorkspaceFile {
                    operation: action.tool.clone(),
                },
                &ctx,
            )?;
            budget.check(Instant::now()).map_err(|e| e.to_string())?;
            return files(plan, root, rt, epoch);
        }
    };
    let app = cmd.get_program().to_string_lossy().into_owned();
    check(ProposedAction::OpenApp { app: app.clone() }, &ctx)?;
    check(
        ProposedAction::FocusWindow {
            target: app.clone(),
        },
        &ActionContext {
            focused_app: Some(app.clone()),
            ..Default::default()
        },
    )?;
    if local::active(&wm)?.address != source.address {
        return Err("Focus changed".into());
    }
    budget.check(Instant::now()).map_err(|e| e.to_string())?;
    let _ = budget.mark_action_and_delay(Instant::now());
    let mut events = WindowEvents::subscribe();
    let pid = {
        let _permit = rt.gate.permit(epoch)?;
        launch(cmd)?
    };
    progress(rt, "Waiting for the new window");
    let window = wait_window(&mut events, &wm, rt, epoch, |w| {
        w.address != source.address
            && w.class.eq_ignore_ascii_case(&app)
            && (app == "chromium" || w.pid == pid)
    })?;
    if app == "chromium" {
        return Ok("New Chromium window focused, page contents unchecked".into());
    }
    let target = browser.ok_or("Missing browser target")?;
    progress(rt, "Preview open · Returning to browser");
    std::thread::sleep(
        budget
            .mark_action_and_delay(Instant::now())
            .max(Duration::from_millis(120)),
    );
    budget.check(Instant::now()).map_err(|e| e.to_string())?;
    let target = local::refresh_browser(&wm, &target)?;
    check_browser(&target)?;
    if local::active(&wm)?.address != window.address {
        return Err("Viewer lost focus".into());
    }
    {
        let _permit = rt.gate.permit(epoch)?;
        local::dispatch_focus(&wm, &target)?;
    }
    wait_window(&mut events, &wm, rt, epoch, |w| {
        w.address == target.address && w.pid == target.pid
    })?;
    Ok("Preview opened and browser focus restored".into())
}
pub(crate) async fn run(
    provider: Option<&dyn Provider>,
    native_plan: Option<Plan>,
    goal: &str,
    root: PathBuf,
    opts: &AgentOptions,
    rt: &RuntimeCtx,
) -> (Outcome, Vec<StepTiming>) {
    let start = Instant::now();
    let mut t = StepTiming {
        step: 1,
        ..Default::default()
    };
    let res: Result<String> = async {
        if opts.max_steps == 0 || !HyprlandIntrospector::is_available() {
            return Err("Workflows require Hyprland and one available step".into());
        }
        let epoch = rt.gate.begin_action()?;
        let _monitor = WaylandTakeoverMonitor::start(rt.gate.clone(), rt.bus.clone(), rt.session)?;
        let mut budget = SessionBudgetTracker::new(opts.budget.clone(), start);
        budget.check(Instant::now()).map_err(|e| e.to_string())?;
        let plan = if let Some(plan) = native_plan {
            progress(rt, "Matched a local workflow");
            plan
        } else {
            let provider = provider.ok_or("No provider configured")?;
            progress(rt, "Waiting for the model to choose an action");
            let turn = TurnId::new();
            let begin = Instant::now();
            let mut stream = provider.stream(request(goal));
            let mut calls = vec![];
            let mut finished = false;
            let mut reply = String::new();
            while let Some(event) = next_event(&mut stream, &rt.gate).await {
                let event = event?;
                if t.ttft_ms == 0 {
                    t.ttft_ms = begin.elapsed().as_millis() as u64
                }
                rt.bus.publish(
                    rt.session,
                    EventKind::Model {
                        turn,
                        event: event.clone(),
                    },
                );
                match event {
                    ProviderEvent::ToolCallComplete {
                        name, arguments, ..
                    } => calls.push((name, arguments)),
                    ProviderEvent::Usage(u) => t.usage = u,
                    ProviderEvent::TextDelta { text } => reply.push_str(&text),
                    ProviderEvent::Finished { reason } => {
                        finished = matches!(reason, FinishReason::Stop | FinishReason::ToolCalls)
                    }
                    _ => (),
                }
            }
            t.model_ms = begin.elapsed().as_millis() as u64;
            t.cost_usd = opts
                .profile
                .as_ref()
                .map(|p| {
                    p.estimate_cost_usd(
                        t.usage.input_tokens,
                        t.usage.output_tokens,
                        t.usage.cached_input_tokens,
                    )
                })
                .unwrap_or_default();
            if t.cost_usd > opts.budget.max_spend_usd {
                return Err("Spend limit exceeded".into());
            }
            if !finished || calls.len() != 1 {
                return Err(format!("Expected one complete workflow. {reply}").into());
            }
            let (name, args) = calls.remove(0);
            serde_json::from_value(json!({"tool":name,"args":args}))?
        };
        let (name, summary) = plan.action();
        validate(&plan, goal)?;
        let action = ActionRef {
            id: ActionId::new(),
            tool: name.into(),
            summary: summary.into(),
            frame: None,
        };
        t.first_action_ms = start.elapsed().as_millis() as u64;
        rt.bus.publish(
            rt.session,
            EventKind::ActionStarted {
                action: action.clone(),
            },
        );
        let act = Instant::now();
        let res = execute(&plan, &root, opts, rt, epoch, &action, &mut budget);
        t.actuate_ms = act.elapsed().as_millis() as u64;
        if let Some(dir) = root.parent() {
            let verified = res.is_ok()
                && rt.gate.state() == GateState::Running
                && match &plan {
                    Plan::PreviewReturn { .. } => true, // execute checked viewer PID and original address
                    Plan::Photo {
                        output,
                        width,
                        height,
                        ..
                    } => image::image_dimensions(root.join(output)).ok() == Some((*width, *height)),
                    _ => false,
                };
            if let Err(error) = crate::recipes::record(dir, goal, &plan, verified) {
                tracing::warn!(%error,"workflow recording unavailable");
            }
        }
        rt.bus.publish(
            rt.session,
            match &res {
                Ok(_) => EventKind::ActionFinished {
                    action,
                    duration_ms: t.actuate_ms,
                },
                Err(e) => EventKind::ActionFailed {
                    action,
                    error: e.to_string(),
                },
            },
        );
        res
    }
    .await;
    t.total_ms = start.elapsed().as_millis() as u64;
    let outcome = match res {
        _ if rt.gate.state() != GateState::Running => Outcome::Stopped(StopReason::UserCommand),
        Ok(msg) => Outcome::Done(msg),
        Err(e) => Outcome::Failed(e.to_string()),
    };
    (outcome, vec![t])
}

#[cfg(test)]
mod tests {
    use super::*;
    use freefall_core::EventBus;
    use freefall_types::{ActuationGate, SessionId};
    use std::sync::Arc;

    #[tokio::test]
    #[ignore = "requires local Ollama with qwen3-vl:4b; planning only"]
    async fn ollama_local_plan() -> Result<()> {
        let provider = crate::run::build_single_provider(
            crate::ProviderArg::OpenaiCompat,
            Some("qwen3-vl:4b"),
            Some("http://127.0.0.1:11434/v1"),
            None,
            None,
            &freefall_core::Config::default(),
        )?;
        let goal = "Save a note called launch.txt that says \"Ready for Friday.\"";
        let mut stream = provider.stream(request(goal));
        let gate = ActuationGate::new();
        let mut calls = Vec::new();
        let mut finished = false;
        while let Some(ev) = next_event(&mut stream, &gate).await {
            match ev? {
                ProviderEvent::ToolCallComplete {
                    name, arguments, ..
                } => {
                    let plan: Plan = serde_json::from_value(json!({"tool":name,"args":arguments}))?;
                    validate(&plan, goal)?;
                    calls.push(plan);
                }
                ProviderEvent::Finished { reason } => {
                    finished = matches!(reason, FinishReason::ToolCalls | FinishReason::Stop)
                }
                _ => (),
            }
        }
        assert!(finished);
        assert!(
            matches!(calls.as_slice(), [Plan::SaveText{file,text}] if file=="launch.txt" && text=="Ready for Friday.")
        );
        Ok(())
    }

    #[test]
    fn planner_has_only_goal_and_semantic_tools() {
        let goal = "Open https://example.org";
        let req = request(goal);
        assert_eq!(req.messages, vec![Message::user_text(goal)]);
        assert_eq!(req.tools.len(), 6);
        let body = serde_json::to_string(&req)
            .expect("serialize")
            .to_lowercase();
        for hint in [
            "shortcut",
            "ctrl",
            "super+",
            "press_key",
            "image_url",
            "/workflow",
        ] {
            assert!(!body.contains(hint));
        }
    }

    #[test]
    fn rejects_unrequested_or_unsafe_targets() {
        for file in [
            "/tmp/a.txt",
            "../a.txt",
            ".secret.txt",
            "invented.txt",
            "a.txt",
        ] {
            assert!(
                validate(
                    &Plan::SaveText {
                        file: file.into(),
                        text: "hello".into()
                    },
                    "save hello in ../a.txt or .secret.txt"
                )
                .is_err()
            );
        }
        for url in [
            "file:///tmp/report",
            "https://user:pass@example.org",
            "https://other.org",
        ] {
            assert!(
                validate(
                    &Plan::Browse { url: url.into() },
                    "open file:///tmp/report https://user:pass@example.org"
                )
                .is_err()
            );
        }
        assert!(
            serde_json::from_value::<Plan>(
                json!({"tool":"browse","args":{"url":"https://example.org","other":1}})
            )
            .is_err()
        );
    }

    #[test]
    fn rejects_translucent_background_before_export() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let rt = RuntimeCtx {
            bus: Arc::new(EventBus::new()),
            session: SessionId::new(),
            gate: Arc::new(ActuationGate::new()),
        };
        let mut logo = image::RgbaImage::from_pixel(4, 4, image::Rgba([255; 4]));
        logo.get_pixel_mut(3, 3)[3] = 250;
        logo.save(tmp.path().join("logo.png"))?;
        let plan = Plan::RemoveBackground {
            source: "logo.png".into(),
            output: "new.png".into(),
        };
        let err =
            files(&plan, tmp.path(), &rt, rt.gate.begin_action()?).expect_err("translucent corner");
        assert!(err.to_string().contains("opaque corners"));
        assert!(!tmp.path().join("new.png").exists());
        Ok(())
    }

    #[test]
    fn no_clobber_no_symlink_and_stop() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let rt = RuntimeCtx {
            bus: Arc::new(EventBus::new()),
            session: SessionId::new(),
            gate: Arc::new(ActuationGate::new()),
        };
        let epoch = rt.gate.begin_action()?;
        let save = Plan::SaveText {
            file: "draft.txt".into(),
            text: "hello".into(),
        };
        files(&save, root, &rt, epoch)?;
        assert!(files(&save, root, &rt, epoch).is_err());
        let mv = Plan::Organize {
            source: "draft.txt".into(),
            folder: "docs".into(),
            filename: "final.txt".into(),
        };
        std::os::unix::fs::symlink(root, root.join("docs"))?;
        assert!(files(&mv, root, &rt, epoch).is_err());
        fs::remove_file(root.join("docs"))?;
        files(&mv, root, &rt, epoch)?;
        files(&save, root, &rt, epoch)?;
        assert!(files(&mv, root, &rt, epoch).is_err());
        assert_eq!(fs::read_to_string(root.join("draft.txt"))?, "hello");
        rt.gate.stop();
        assert!(
            files(
                &Plan::SaveText {
                    file: "new.txt".into(),
                    text: "hello".into()
                },
                root,
                &rt,
                epoch
            )
            .is_err()
        );
        assert!(!root.join("new.txt").exists());
        Ok(())
    }
}

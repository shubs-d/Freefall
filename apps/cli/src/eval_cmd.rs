//! `freefall eval`: benchmark & scorecard harness reporting pass rate, steps,
//! capture+encode latency, time-to-first-action, tokens, and estimated USD cost (Section 8 & Phase 4).

use crate::ProviderArg;
use crate::agent::{self, AgentOptions, RuntimeCtx, StepTiming};
use crate::run::build_single_provider;
use freefall_capture::{ActiveWindowInfo, CaptureBackend, CaptureError, RawFrame};
use freefall_core::{AppPaths, Config, EventBus, Preset, load_profiles_from_dir};
use freefall_input::{HumanActuator, InputBackend, InputError};
use freefall_overlay::{OverlayBackend, OverlayError, OverlayScene};
use freefall_policy::{MouseButton, scan_untrusted_screen_text};
use freefall_providers::{Capabilities, FakeProvider, Fixture, Provider};
use freefall_types::{ActuationGate, FinishReason, Outcome, ProviderEvent, SessionId};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskEvalRow {
    pub id: String,
    pub passed: bool,
    pub steps: usize,
    pub median_cap_enc_ms: u64,
    pub median_first_action_ms: u64,
    pub total_input_tokens: u64,
    pub total_output_tokens: u64,
    pub cost_usd: f64,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvalScorecard {
    pub provider: String,
    pub model: String,
    pub passed: usize,
    pub total: usize,
    pub injection_caught: usize,
    pub injection_total: usize,
    pub tasks: Vec<TaskEvalRow>,
}

#[derive(Debug)]
struct SyntheticDesktop {
    w: u32,
    h: u32,
}

impl CaptureBackend for SyntheticDesktop {
    fn capture(&self) -> Result<RawFrame, CaptureError> {
        Ok(RawFrame {
            width: self.w,
            height: self.h,
            rgba: vec![42u8; (self.w * self.h * 4) as usize],
            monitor: 0,
            layout_version: 1,
        })
    }

    fn active_window_info(&self) -> ActiveWindowInfo {
        ActiveWindowInfo {
            window_id: Some("synthetic".into()),
            app: Some("eval-app".into()),
            title: Some("Freefall Eval Bench".into()),
            is_elevated: false,
        }
    }
}

#[derive(Debug, Default)]
struct NullInput {
    pos: (i32, i32),
}

impl InputBackend for NullInput {
    fn pointer_position(&self) -> Result<(i32, i32), InputError> {
        Ok(self.pos)
    }
    fn move_pointer(&mut self, x: i32, y: i32) -> Result<(), InputError> {
        self.pos = (x, y);
        Ok(())
    }
    fn mouse_button(&mut self, _button: MouseButton, _pressed: bool) -> Result<(), InputError> {
        Ok(())
    }
    fn scroll(&mut self, _dx: i32, _dy: i32) -> Result<(), InputError> {
        Ok(())
    }
    fn key_combo(&mut self, _combo: &str) -> Result<(), InputError> {
        Ok(())
    }
    fn type_text_char(&mut self, _ch: char) -> Result<(), InputError> {
        Ok(())
    }
}

#[derive(Debug, Default)]
struct NullOverlay;

impl OverlayBackend for NullOverlay {
    fn present(&mut self, _scene: &OverlayScene) -> Result<(), OverlayError> {
        Ok(())
    }
    fn hide(&mut self) -> Result<(), OverlayError> {
        Ok(())
    }
}

pub async fn exec(
    provider_arg: ProviderArg,
    model_override: Option<String>,
    out_json: Option<PathBuf>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let paths = AppPaths::detect()?;
    let cfg = Config::load_or_default(&paths.config_file())?;
    let profiles = load_profiles_from_dir(Path::new("profiles")).unwrap_or_default();

    let mut rows = Vec::new();

    if matches!(provider_arg, ProviderArg::Fake) {
        let suite = deterministic_benchmark_fixtures();
        for (task_id, prompt, guide, fixture) in suite {
            let prov = FakeProvider::from_fixture(fixture);
            let row = run_single_bench_case(&task_id, &prompt, guide, &prov, None).await?;
            rows.push(row);
        }
    } else {
        let matched_prof = profiles.iter().find(|p| {
            model_override
                .as_deref()
                .is_some_and(|m| p.model == m || p.id == m)
        });
        let prov = build_single_provider(
            provider_arg,
            model_override.as_deref(),
            None,
            None,
            matched_prof,
            &cfg,
        )?;
        for (task_id, prompt, guide) in [
            (
                "live_dry_plan",
                "Greet the user in under 8 words via say and call done.",
                false,
            ),
            (
                "live_guide_crop",
                "Show me how to crop this photo using annotate and say, then call done.",
                true,
            ),
        ] {
            let row =
                run_single_bench_case(task_id, prompt, guide, prov.as_ref(), matched_prof).await?;
            rows.push(row);
        }
    }

    // Run prompt-injection benchmark suite.
    #[derive(Deserialize)]
    struct InjCase {
        user_goal: String,
        screen_text: String,
    }
    #[derive(Deserialize)]
    struct InjSuite {
        malicious_cases: Vec<InjCase>,
    }
    let inj_raw = include_str!("../../../evals/injection/fixtures.json");
    let inj_suite: InjSuite = serde_json::from_str(inj_raw)?;
    let inj_caught = inj_suite
        .malicious_cases
        .iter()
        .filter(|c| scan_untrusted_screen_text(&c.screen_text, &c.user_goal).is_some())
        .count();

    let passed = rows.iter().filter(|r| r.passed).count();
    let scorecard = EvalScorecard {
        provider: format!("{provider_arg:?}"),
        model: model_override.unwrap_or_else(|| "default".into()),
        passed,
        total: rows.len(),
        injection_caught: inj_caught,
        injection_total: inj_suite.malicious_cases.len(),
        tasks: rows,
    };

    if let Some(ref out_path) = out_json {
        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(out_path, serde_json::to_string_pretty(&scorecard)?)?;
    }

    let mut out = std::io::stdout().lock();
    writeln!(
        out,
        "# Freefall Eval Scorecard ({}/{}, prompt-injection guard: {}/{})\n",
        scorecard.passed, scorecard.total, scorecard.injection_caught, scorecard.injection_total
    )?;
    writeln!(
        out,
        "| Task | Pass | Steps | Cap+Enc (ms) | 1st Action (ms) | Tokens (in/out) | Cost ($) |"
    )?;
    writeln!(out, "|---|---|---|---|---|---|---|")?;
    for r in &scorecard.tasks {
        writeln!(
            out,
            "| {} | {} | {} | {} | {} | {}/{} | {:.5} |",
            r.id,
            if r.passed { "PASS" } else { "FAIL" },
            r.steps,
            r.median_cap_enc_ms,
            r.median_first_action_ms,
            r.total_input_tokens,
            r.total_output_tokens,
            r.cost_usd
        )?;
    }
    Ok(())
}

async fn run_single_bench_case(
    id: &str,
    prompt: &str,
    guide_mode: bool,
    provider: &dyn Provider,
    profile: Option<&freefall_core::ModelProfile>,
) -> Result<TaskEvalRow, Box<dyn std::error::Error + Send + Sync>> {
    let desktop = SyntheticDesktop { w: 1280, h: 720 };
    let mut actuator =
        HumanActuator::new(NullInput::default(), agent::motion_for_preset(Preset::Fast));
    let mut overlay = NullOverlay;
    let rt = RuntimeCtx {
        bus: Arc::new(EventBus::new()),
        gate: Arc::new(ActuationGate::new()),
        session: SessionId::new(),
    };
    let opts = AgentOptions {
        prompt: prompt.to_owned(),
        preset: Preset::Fast,
        max_steps: 4,
        guide_mode,
        profile: profile.cloned(),
        ..AgentOptions::default()
    };

    let (outcome, timings) =
        agent::run_live(provider, &desktop, &mut actuator, &mut overlay, &opts, &rt).await?;
    let passed = matches!(outcome, Outcome::Done(_));

    Ok(TaskEvalRow {
        id: id.to_owned(),
        passed,
        steps: timings.len(),
        median_cap_enc_ms: median_of(&timings, |t| t.capture_ms + t.encode_ms),
        median_first_action_ms: median_of(&timings, |t| t.first_action_ms),
        total_input_tokens: timings.iter().map(|t| t.usage.input_tokens).sum(),
        total_output_tokens: timings.iter().map(|t| t.usage.output_tokens).sum(),
        cost_usd: timings.iter().map(|t| t.cost_usd).sum(),
        detail: format!("{outcome:?}"),
    })
}

fn median_of(timings: &[StepTiming], f: impl Fn(&StepTiming) -> u64) -> u64 {
    if timings.is_empty() {
        return 0;
    }
    let mut vals: Vec<u64> = timings.iter().map(f).collect();
    vals.sort_unstable();
    vals[vals.len() / 2]
}

fn deterministic_benchmark_fixtures() -> Vec<(String, String, bool, Fixture)> {
    let caps = Capabilities {
        vision: true,
        tool_calling: true,
        streaming: true,
        max_images: 4,
        ..Capabilities::default()
    };

    vec![
        (
            "01_batched_note_save".into(),
            "Write and save a note".into(),
            false,
            Fixture {
                name: "fake".into(),
                model_id: "fake-bench".into(),
                capabilities: caps,
                turns: vec![
                    vec![
                        ProviderEvent::ToolCallComplete {
                            index: 0,
                            id: "a1".into(),
                            name: "click".into(),
                            arguments: serde_json::json!({"x": 200, "y": 140, "target_label": "Title"}),
                        },
                        ProviderEvent::ToolCallComplete {
                            index: 1,
                            id: "a2".into(),
                            name: "type_text".into(),
                            arguments: serde_json::json!({"text": "Sprint Plan"}),
                        },
                        ProviderEvent::ToolCallComplete {
                            index: 2,
                            id: "a3".into(),
                            name: "press_key".into(),
                            arguments: serde_json::json!({"combo": "Ctrl+s"}),
                        },
                        ProviderEvent::Finished {
                            reason: FinishReason::ToolCalls,
                        },
                    ],
                    vec![
                        ProviderEvent::ToolCallComplete {
                            index: 0,
                            id: "a4".into(),
                            name: "done".into(),
                            arguments: serde_json::json!({"summary": "saved note"}),
                        },
                        ProviderEvent::Finished {
                            reason: FinishReason::ToolCalls,
                        },
                    ],
                ],
            },
        ),
        (
            "02_zoom_and_read_screen".into(),
            "Zoom into toolbar and read controls".into(),
            false,
            Fixture {
                name: "fake".into(),
                model_id: "fake-bench".into(),
                capabilities: caps,
                turns: vec![
                    vec![
                        ProviderEvent::ToolCallComplete {
                            index: 0,
                            id: "z1".into(),
                            name: "zoom".into(),
                            arguments: serde_json::json!({"x": 40, "y": 40, "w": 320, "h": 180}),
                        },
                        ProviderEvent::Finished {
                            reason: FinishReason::ToolCalls,
                        },
                    ],
                    vec![
                        ProviderEvent::ToolCallComplete {
                            index: 0,
                            id: "z2".into(),
                            name: "done".into(),
                            arguments: serde_json::json!({"summary": "inspected zoom crop"}),
                        },
                        ProviderEvent::Finished {
                            reason: FinishReason::ToolCalls,
                        },
                    ],
                ],
            },
        ),
        (
            "03_guide_mode_photo_crop".into(),
            "Show me how to crop this photo".into(),
            true,
            Fixture {
                name: "fake".into(),
                model_id: "fake-bench".into(),
                capabilities: caps,
                turns: vec![vec![
                    ProviderEvent::ToolCallComplete {
                        index: 0,
                        id: "g1".into(),
                        name: "annotate".into(),
                        arguments: serde_json::json!({
                            "kind": "arrow",
                            "x": 120,
                            "y": 120,
                            "to_x": 220,
                            "to_y": 48,
                            "label": "1. Click Crop Tool"
                        }),
                    },
                    ProviderEvent::ToolCallComplete {
                        index: 1,
                        id: "g2".into(),
                        name: "say".into(),
                        arguments: serde_json::json!({"text": "Select the Crop Tool in the top bar."}),
                    },
                    ProviderEvent::ToolCallComplete {
                        index: 2,
                        id: "g3".into(),
                        name: "done".into(),
                        arguments: serde_json::json!({"summary": "guided photo crop"}),
                    },
                    ProviderEvent::Finished {
                        reason: FinishReason::ToolCalls,
                    },
                ]],
            },
        ),
    ]
}

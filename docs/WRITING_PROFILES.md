# Writing Model Profiles & Extending Freefall

## 1. Authoring a Model Profile (`profiles/*.yaml`)

Model profiles are pure declarative YAML files validated by `freefall_core::ModelProfile::load_from_file` (and tested automatically on every PR by `cargo test -p freefall-core`).

```yaml
id: my-local-vlm
provider: openai_compat          # openai_compat | groq | anthropic | gemini
model: my-org/my-vlm-7b
default_base_url: http://127.0.0.1:8080/v1
recommended_preset: balanced     # careful | balanced | fast
max_long_edge: 1024              # 256..=4096
target_fps: 6                    # 1..=30
capabilities:
  vision: true
  tool_calling: false            # false activates JsonToolFallbackProvider automatically
  streaming: true
  native_audio: false
  native_video: false            # true activates RealtimeTransport instead of FilmstripTransport
  max_images: 2                  # >= 1
  prompt_caching: false
  json_schema: true
  coord_convention:
    kind: normalized_xy          # image_pixels | normalized_xy | normalized_yx
    scale: 1000
pricing:
  input_per_1m_usd: 0.0
  output_per_1m_usd: 0.0
  cached_input_per_1m_usd: 0.0
quirks:
  - "Short notes for contributors and `freefall doctor`."
```

Run `cargo test -p freefall-core` to validate your new profile!

## 2. Extension Points in Rust

- **Custom Provider (`crates/providers/src/traits.rs`):** Implement `Provider` (`name`, `model_id`, `capabilities`, `stream(ChatRequest) -> ProviderStream`). All HTTP calls **must** use `EgressClient`.
- **Custom Grounder (`apps/cli/src/grounding.rs`):** Add a stage inside `ground_action(ProposedAction, &HybridSnapshot)` (for example, calling a dedicated local GUI-grounding server between `A11y`/`OCR` and `Planner` coordinates).
- **Custom Platform Backend (`crates/{capture,input,overlay}`):** Implement `CaptureBackend`, `InputBackend`, and `OverlayBackend`. Never bypass `HumanActuator` or `ActuationGate`.

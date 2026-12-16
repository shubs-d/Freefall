# Provider & Local Runtime Setup Guide

Freefall never stores API keys in `config.toml` or environment dumps. All secrets live in your OS keychain under service `dev.freefall.app`.

## 1. Google Gemini (Recommended Fast Hosted Vision)

```bash
printf '%s' 'YOUR_GEMINI_API_KEY' | freefall key set gemini
freefall doctor --calibrate --provider gemini
freefall run "Open text editor and type Hello World" --provider gemini
```
- Uses `profiles/gemini-3.5-flash-lite.yaml` (`gemini-3.5-flash-lite`, `0..1000` normalized coordinates).

## 2. Groq (Fast Inference + Cloud Whisper STT)

```bash
printf '%s' 'gsk_...' | freefall key set groq
# Pair with --fallback-provider gemini to avoid free-tier 8,000 TPM rate-limit pauses:
freefall run "Fill out the open form" --provider groq --fallback-provider gemini
# Use Groq's ~200ms whisper-large-v3-turbo for voice control:
freefall voice --provider gemini --stt groq
```

## 3. OpenAI & OpenRouter

```bash
printf '%s' 'sk-...' | freefall key set openai
freefall run "Search for Rust 2024 release notes" \
  --provider openai-compat \
  --base-url https://api.openai.com/v1 \
  --model gpt-4.1-mini \
  --api-key-account openai
```
For OpenRouter, set `--base-url https://openrouter.ai/api/v1` and `--api-key-account openrouter`.

## 4. Anthropic Claude

```bash
printf '%s' 'sk-ant-...' | freefall key set anthropic
freefall run "Organize my Downloads folder" --provider anthropic --model claude-sonnet-4-20250514
```

## 5. Local Models (Ollama, LM Studio, llama.cpp, vLLM) — 100% Offline

Nothing leaves your machine when pointing at `127.0.0.1` / `localhost`:

```bash
# Ollama (:11434)
ollama pull qwen2.5vl:7b
freefall run "Describe the focused window via say and call done" \
  --provider openai-compat \
  --base-url http://127.0.0.1:11434/v1 \
  --model qwen2.5vl:7b

# vLLM / llama.cpp serving UI-TARS-1.5-7B (:8000)
freefall run "Click the Settings gear icon" \
  --provider openai-compat \
  --base-url http://127.0.0.1:8000/v1 \
  --model ByteDance-Seed/UI-TARS-1.5-7B
```
When a matching profile in `profiles/` has `tool_calling: false`, Freefall automatically wraps the adapter in `JsonToolFallbackProvider` with JSON repair.

# BUA Dive 5 — Sub-1B CPU Local Model & FlashCUA Architecture Blueprint

**Companion deep-dive to [DIVE5.md](../DIVE5.md)**

> **Goal:** Combine **[Pranjal2041/FlashCUA](https://github.com/Pranjal2041/FlashCUA)**'s real-time systems engineering (~100 ms loop, zero-preamble `«` prefill, streaming RIL, AoT compaction, 80 ms Earlybird ASR) and **Skydive's** concurrent perception/reasoning/execution UX with a **custom-trained sub-1B parameter local CPU model stack (`Dive-Reflex-0.6B` + `Dive-Ground-0.5B`)** that runs offline on ordinary laptops, executes routine live voice/screen actions in **`< 200 ms`**, and acts as a **universal high-speed bridge from the desktop screen to ANY cloud LLM** (Codex, Antigravity, Claude, OpenAI, Gemini, DeepSeek, Freebuff). Budgeted specifically for **Colab Pro (A100 + L4)** via `colab` CLI and **2× Kaggle T4s**.

---

## 1. Technical Teardown of `Pranjal2041/FlashCUA`

Inspecting `Pranjal2041/FlashCUA` (`README.md`, `live/DESIGN.md`, `live/README.md`, `live/ril.py`, `asr/earlybird.py`) shows how CMU L3 Lab hit **~100 ms capture-to-click** and **219 ms/target on Aim Trainer (2.3× faster than Skydive's 504 ms)** — and why pairing those techniques with BUA Dive's UIA tree + Sub-1B CPU model eliminates FlashCUA's 31 GiB B300/RTX 3090 GPU requirement.

### FlashCUA's 6 Core Techniques Mapped to BUA Dive

| # | FlashCUA Technique (from source) | Measured Effect in FlashCUA | BUA Dive Adoption |
|---|---|---|---|
| **1** | **Forced `«` Assistant Prefill Tail** (`live/DESIGN.md`) | Eliminated **76% of pre-action text** — token #1 is immediately the action verb (`click!`, `type!`, `key!`), making thinking/preamble structurally impossible. | Wire into local GGUF (`Dive-Reflex-0.6B`) + Anthropic/vLLM BYOK; enforce `steps_first` across all cloud providers. |
| **2** | **Real-Time Interaction Language (RIL) + Char-by-Char Live Typing** (`live/ril.py`) | Shrinks clicks from ~50 JSON tokens to `< 10` tokens (`«click!511,413»`) and streams `("text", chunk)` **while `type!"..."` is still generating** (`«type!"Hello">key!return»`). | Extend BUA Dive's existing [ril.rs](../crates/buadive-providers/src/ril.rs) to emit incremental text chunks into [draft_stream.rs](../crates/buadive-agent/src/draft_stream.rs) and make RIL the native grammar of `Dive-Reflex-0.6B`. |
| **3** | **Always-On 100 ms Tile/Vision Lane** (`live/DESIGN.md`, `live/net/`) | Captures changed screen tiles every 100 ms on a dedicated lane so the newest frame is already encoded **before** the instruction arrives. | Add continuous background `observer.rs` ring feeding UIA diffs + 48-tile dirty crops (`0 ms` wait at turn boundary). |
| **4** | **Ahead-of-Time Context Compaction (`shrink_ahead`)** (`live/README.md`) | Collapses older screenshots to `714×420` (182 tokens vs 882) in **~21 ms idle slices** between turns instead of a `170 ms` mid-turn stall. | Upgrade D4.6 `visual_history_compaction` to pre-downscale old frames asynchronously during execution gaps. |
| **5** | **`Earlybird-29M` Predictive Streaming ASR** (`asr/earlybird.py`) | **17 MB** 4-bit Moonshine streaming model emitting updates every **80 ms** with per-word probabilities AND **next 1–2 word prediction (`guess`)**. | Add as optional ultra-low-latency English voice backend alongside Cohere/Moonshine/Urdu (cuts first-partial latency from `500 ms` → `80 ms`). |
| **6** | **Hard Production Failure Lessons** (`live/DESIGN.md`) | (a) OS paint lag is `26–106 ms` → base models false-alarm `"it failed"` & double-click (`6%` clicks, `16%` typing); (b) **11%** of base-model `type!"..."` calls forgot closing quotes, and wrong formatting self-reinforces (`96%` next-turn failure); (c) **1 program per turn** prevents duplicate clicks; (d) FlashCUA's own closing note: *"Left: A model trained for this: 10 turns a second, no words before the action."* | **GBNF grammar constraint** + **direct RIL training** drops syntax failures to **0.0%**; BUA Dive's `dt=Xms` tag & `verify.rs` prevent paint-lag double-clicks. |

---

## 2. Sub-1B CPU Model Architecture: The Screen-to-Any-LLM Bridge

### Honest CPU Latency Roofline
On a typical modern laptop CPU (8–16 cores, dual-channel DDR4/DDR5, 40–80 GB/s memory bandwidth) running **GGUF Q4_K_M** in `llama.cpp`:
- **0.6B text/DOM model (`~390 MB` weights):**
  - System prompt KV cache pinned once at startup: **`0 ms`** per turn.
  - Incremental prefill (`250` UIA+voice tokens): **`~25–65 ms`**.
  - RIL output decode (`6–12` tokens @ `60–110 tok/s`): **`~55–120 ms`**.
  - **Total CPU turn time: `80–185 ms`** (no GPU, no internet, `$0`).
- **Raw 1080p full-screen sub-1B VLM on pure CPU:**
  - Encoding a full 1280×720 image through a standard ViT on CPU takes **`800–2,500 ms`** — too slow for every step and loses fine icon detail.
  - **Solution:** Separate **Text/DOM + Streaming-Voice Reflex (`Dive-Reflex-0.6B`)** from **On-Demand Cropped Visual Grounding (`Dive-Ground-0.5B`)** running on **`384×384` dirty-region / Set-of-Mark crops** (`100–220 ms` CPU, or **`15–40 ms` on any iGPU via `ggml-vulkan.dll`** which BUA Dive already ships!).

### Four Operating Modes (Including Concurrent Thought-Stream Bridging)

1. **Mode A — Autonomous Instant Reflex (Default for Live Voice & Routine UIA Control, 0 Cloud Calls):**
   - At word 3 (`"open youtube and"`), `Earlybird-29M` emits partial → `Dive-Reflex-0.6B` outputs `«open!"https://youtube.com"»` in **90 ms** → browser opens **while you are still talking**.
   - On `"search mrbeast"`, `Dive-Reflex-0.6B` sees YouTube search box `e4` in UIA → outputs `«click!e4>type!"MrBeast">key!return»` in **110 ms**.
2. **Mode B — Local Visual Grounder Bridge for ANY Cloud LLM:**
   - Any cloud LLM (even text-only or ultra-cheap fast models like Groq Llama, Cerebras, DeepSeek, Grok, Pi, Codex `Off`) can emit `«find!"Download PDF icon"»` → `Dive-Ground-0.5B` resolves exact `(x, y)` locally on CPU/Vulkan in `~120–240 ms` (cutting cloud image upload bytes by **85–95%**).
3. **Mode C — Seamless System 2 Escalation (`«escalate!plan,"..."»` / `«escalate!vision,"..."»`):**
   - For complex multi-app reasoning (LibreOffice formulas, GIMP, coding, essays, canvas drawing), `Dive-Reflex-0.6B` hands off cleanly in `< 80 ms` to whichever cloud provider the user selected.
4. **Mode D — Concurrent Cloud Thought-Stream Watcher (Skydive Collaboration Layer):**
   - While a cloud System 2 model is still streaming `TurnDelta::Thought`, BUA Dive's speculative scanner (and optionally `Dive-Reflex-0.6B`) pre-verifies referenced UIA IDs, pre-glides the visual cursor toward the target, and (when opt-in guarded reversible pre-execution is enabled) dispatches safe reversible navigation (`open_url` / `switch_tab`) concurrently before `TurnDelta::Text` even begins.

---

## 3. Verified Sub-1B Base Model Candidates

### Model 1 (`Dive-Reflex-0.6B` — Text + UIA DOM + Live Voice → RIL)

| Candidate | Params | Q4_K_M Size | CPU Speed (8-core Laptop) | Native `llama.cpp` | Verdict |
|---|---:|---:|---:|:---:|---|
| **`Qwen/Qwen3-0.6B`** | **0.60B** | **~390 MB** | **60–110 tok/s** | **Tier-1** | **PRIMARY PICK.** Apache 2.0, native `/no_think`, 151K multilingual vocab (English, Urdu, Arabic, Russian, Indonesian), full-param BF16 SFT fits on L4/A100 in `< 2 hrs`. |
| `Qwen/Qwen2.5-0.5B-Instruct` | 0.49B | ~330 MB | 75–125 tok/s | Tier-1 | Backup smaller ablation (~330 MB). |

### Model 2 (`Dive-Ground-0.5B` — Crop/Screen Vision → `(x,y)` / `#N` RIL)

| Candidate | Params | Vision Backbone | GGUF + `mmproj` Size | CPU / Vulkan ViT Speed | Verdict |
|---|---:|---|---:|---|---|
| **`LiquidAI/LFM2-VL-450M`** | **450M** | SigLIP2-base + LFM2 hybrid conv/attn | ~340 MB | **Fastest CPU prefill & decode** ($O(1)$ conv state) | **PRIMARY PICK #1** |
| **`apple/FastVLM-0.5B`** | **~500M** | **FastViT-HD** (3.2× faster ViT TTFT) | ~380 MB | **Best high-res UI sharpness per ms** | **PRIMARY PICK #2** (head-to-head on L4) |
| **`HuggingFaceTB/SmolVLM2-500M-Video-Instruct`** | **500M** | SigLIP + SmolLM2-360M | ~380 MB | Mature `libmtmd` GGUF | **BASELINE CONTROL** |

---

## 4. Exact Input/Output Contract (Zero-Think RIL Grammar)

### Prompt Format for `Dive-Reflex-0.6B` (~220–380 tokens total)
```text
<|im_start|>system
RIL desktop reflex. Emit ONLY one «...» command. Never think or explain.
Verbs: click!id|x,y | dbl!id | rclick!id | type!"txt" | key!combo | scroll!dir,n | open!"url" | app!"name" | switch!"target" | find!"visual_desc" | wait_speech! | noop! | confirm!action | escalate!vision|plan,"why" | done!"msg"<|im_end|>
<|im_start|>user
APP: msedge.exe | WIN: "YouTube" [0,0..1920,1080]
TABS: ["YouTube", "WhatsApp", "GitHub"]
SPEECH[partial,w=3]: "open github and"
HIST: []
DOM:
e1 edit "Search" @(640,95)
e2 btn "Home" @(80,180)
e3 link "Subscriptions" @(80,260)<|im_end|>
<|im_start|>assistant
«switch!"github"»<|im_end|>
```

- **Prefill-Locked `«`:** At inference time, BUA Dive appends `<|im_start|>assistant\n«` so token #1 is immediately a verb — zero `<think>` tokens possible.
- **GBNF Grammar Lock:** `llama_sampler_init_grammar` enforces valid RIL syntax (`0.0%` syntax error rate).
- **Mid-Sentence Streaming Discipline:** Safe reversible prefix (`"open youtube and"`) → fires immediately; incomplete/unsafe prefix (`"send a message to"`) → `«wait_speech!»`; consequential action (`Send` / `Delete` / `Pay`) → `«confirm!...»`; hard/canvas screen → `«escalate!vision|plan,"..."»`.

---

## 5. Dataset Curation & Distillation Pipeline

### A. `Dive-Reflex-0.6B` Corpus (~220K Examples, ~70M Tokens)

| Slice | Examples | Construction |
|---|---:|---|
| **1. BUA Dive Real UIA/AT-SPI Distilled Trajectories** | 60,000 | Real Windows/Linux/macOS UIA trees + Dive Arena / Dive 4 sandbox fixtures + everyday apps; distilled from `GPT-6.3-Astra` / `Claude Sonnet 5.6` / `Gemini Neon` into strict verified RIL (all thinking stripped). |
| **2. Streaming Partial-Speech & Correction Slices** | 60,000 | Prefix-sliced utterances ($w = 1, 2, 3, 4\dots$ words) + mid-sentence replacements (`"no wait, twitch"`) + ASR phonetic noise + multilingual Urdu/Arabic/Russian/Indonesian + courtesy/stop phrases (`«noop!»`). |
| **3. Public Accessibility-Tree GUI Corpora** | 60,000 | **Mind2Web**, **Wave-UI**, **OS-Atlas (Desktop/Web DOM splits)**, and **OmniAct** converted into BUA Dive's compact `e1 role "name" @(x,y)` DOM format + RIL targets. |
| **4. Escalation, Grounding & Safety Negatives** | 40,000 | Zero-UIA canvases (`«escalate!vision»` / `«find!"..."»`), complex multi-app workflows (`«escalate!plan»`), consequential buttons (`«confirm!...»`), and `dt < 400 ms` settling states (`«noop!»`). |

### B. `Dive-Ground-0.5B` Corpus (~350K Image–BBox Pairs)
- **200K Desktop & Web Grounding Core:** Curated desktop + web subset of `cckevinn/GUI-Actor-Data` (UGround + Wave-UI) and `OS-Copilot/OS-Atlas-data`.
- **100K Multi-Scale Dirty-Region / ROI Crops:** `384×384` jittered crops around targets from 1080p/1440p screens, normalized to `0..999` (`«click!511,413»`), cutting CPU ViT tokens `4×–6×`.
- **50K Set-of-Mark (`#1..#48`) & Not-Found Negatives:** BUA Dive SoM badges (`«click!#14»`) + 15% absent-target negatives (`«not_found!»`).

---

## 6. Compute Budget & Training Schedule (Colab Pro A100 + L4 + 2× Kaggle T4)

| Stage | Model | Hardware | Est. Time | Est. Colab CU |
|---|---|---|---:|---:|
| **0. Data Prep, UIA→RIL & Partial Slicing** | Both | **2× Kaggle T4 (Free)** | 4–6 hrs | **0 CU** |
| **1. Reflex Full-Param BF16 SFT (220K, 3 ep)** | `Dive-Reflex-0.6B` | **Colab Pro A100** *(or L4)* | **~1.5 hrs** *(4.5 hrs L4)* | **~10–18 CU** |
| **2. Reflex Verifiable-Reward GRPO (20K)** | `Dive-Reflex-0.6B` | **Colab Pro L4** (~2.1 CU/hr) | **~3.0 hrs** | **~6–7 CU** |
| **3. Grounder 3-Way Shootout (25K each)** | `LFM2-VL` / `FastVLM` / `SmolVLM2` | **Colab Pro L4** | **~3.0 hrs** | **~6–7 CU** |
| **4. Grounder Full Multimodal SFT (350K, 2 ep)** | `Dive-Ground-0.5B` (winner) | **Colab Pro A100** | **~6.0 hrs** | **~66–78 CU** |
| **5. Grounder Verifiable GRPO (25K hard UIs)** | `Dive-Ground-0.5B` | **Colab Pro A100** | **~2.5 hrs** | **~28–33 CU** |
| **6. Domain `imatrix` GGUF Q4_K_M/Q5_K_M + Evals** | Both | **2× Kaggle T4 (Free)** | 4 hrs | **0 CU** |
| **TOTAL (Both Models End-to-End)** | **Reflex + Grounder** | **All 3 Tiers** | **~20 hrs GPU** | **~115–145 CU** |

### Exact Training Config & Deterministic GRPO Rewards
- **Full-Param BF16 SFT** (`TRL` / `LLaMA-Factory` + FlashAttention-2 + Liger-Kernel, loss masked ONLY on assistant tokens after `«`, checkpoints pushed to Hugging Face `alisharjeell/*` every 500 steps):
  - `Dive-Reflex-0.6B`: `Qwen/Qwen3-0.6B`, `max_seq_len=1024`, `packing=true`, `eff_batch=128`, `lr=5e-5` cosine, `3 epochs`.
  - `Dive-Ground-0.5B`: 10% ViT freeze warmup, then full ViT (`1e-5`) + Projector (`1e-4`) + LLM (`3e-5`), `eff_batch=64`, `2 epochs`.
- **Stage-2 Verifiable GRPO** (`num_generations=8`, `beta=0.04`, `lr=5e-6`, zero LLM judge):
  - **Reflex reward:** exact action match (`+1.0`), safety `«confirm!...»` alignment (`+1.0`; unguarded consequential click **`-3.0`**), `«wait_speech!»` on ambiguous partial (`+1.0`; premature wrong target `-1.5`), calibrated escalation (`+0.9`; non-existent ID `-2.0`), invalid syntax (`-2.0`), token brevity (`-0.015 × max(0, tokens - 10)`).
  - **Grounder reward:** point-in-bbox hit (`+1.0`) + Gaussian center-distance shaping (`+0.25 × exp(-d / diag)`), true `«not_found!»` (`+1.0`; false positive `-1.5`).
- **Domain `imatrix` Quantization (Kaggle T4):** Build importance matrix on 500 real BUA Dive UIA+RIL prompts (protecting `« ! > »` and coordinate weights) → export `Q4_K_M` (~390 MB) & `Q5_K_M` (~460 MB).

---

## 7. Pure-Rust In-Process Runtime & Go/No-Go Gates

- **Optional Download Pack (`%LOCALAPPDATA%\BUADive-Computer\reflex-pack\`):** Dynamically loads `llama.dll` + `mtmd.dll` + existing `ggml-cpu`/`ggml-vulkan` via `libloading` (keeps main `buadive.exe <= 25 MiB`, SHA-256 verified).
- **Pinned System KV Cache + GBNF Grammar Sampler (`crates/buadive-providers/src/local_reflex.rs`):** Evaluates the 120-token RIL system prompt once on load (`0 ms` per-turn system prefill), forces `«` prefix, and streams RIL atoms directly into `RilStreamParser` + `draft_stream.rs`.
- **Target Voice-to-Action Latency on Laptop CPU:** `Earlybird-29M` (`80–160 ms`) + continuous UIA (`0–12 ms`) + `Dive-Reflex-0.6B` (`80–180 ms`) + native execute (`10 ms`) = **`~170–360 ms`** *(10×–15× faster than current `2.6–4.5 s` cloud turns)*.
- **Promotion Gates:** `Dive-Reflex-0.6B` `>= 94%` exact DOM action accuracy, `0.0%` syntax errors, `< 0.5%` unguarded consequential actions, `>= 85%` escalation F1, `<= 200 ms` p95 CPU turn time (`<= 650 MB` RSS); `Dive-Ground-0.5B` `>= 72%` `ScreenSpot-v2` (`>= 82%` on `384×384` crops).

---

## 8. 3-Tier Local AI Roadmap (`Dive-Reflex-0.6B` + `OneJev-0.8B` + `Dive-Vision-0.8B`)

To avoid losing context across sessions, this section records the full local model progression combining text/UIA speed, multimodal System-1 verification, and live video-stream vision for games and DOM-blind apps:

| Tier | Model & Base | Footprint (GGUF) | Hardware Speed | Exact Role in BUA Dive |
|---|---|---|---|---|
| **Tier 1 (Live v1)** | **`Dive-Reflex-0.6B`** (`Qwen/Qwen3-0.6B` BF16 SFT + GRPO + domain `imatrix`) | **~390 MB** (`Q4_K_M`, zero mmproj) | **~80–180 ms** pure CPU (`i7-12700H`) | **Hands & Reflexes:** Instant offline UIA DOM + 3-word partial-speech RIL v2 action chains (`click!`, `type!`, `open!`, `switch!`, `confirm!`, `wait_speech!`, `escalate!`). Handles ~85% of desktop tasks with 0 screenshots and 0 cloud cost. |
| **Tier 2 (1-Click Add-on)** | **`OmniJev/OneJev-0.8B`** (`Qwen/Qwen3.5-0.8B` Apache 2.0, `mradermacher/OneJev-0.8B-GGUF`) | **752 MB** (`641 MB Q4_K_M` + `111 MB mmproj-Q8_0`) | **~40–80 ms** text CPU · **~150–350 ms** downscaled screenshot CPU | **Eyes & Conscience (Complementary, NEVER blocks fast DOM path!):** Pure-Rust `llama-server` single-token logprob readout (`n_probs`, 0 Python!).<br>1. Free offline drop-in backend for `jev.rs` (`is_aside` + early `navigation` on Windows/macOS/Linux).<br>2. Async local visual verification (`done`, `loading`, `blocker: none\|popup_modal\|captcha\|login_wall\|error_dialog`) replacing slow 2–5s cloud VLM verification turns. |
| **Tier 3 (v2 Live Video Stream)** | **`Dive-Vision-0.8B`** (`Qwen/Qwen3.5-0.8B` fine-tuned on UIA RIL + ScreenSpot/OS-Atlas/GroundUI + 2-frame motion pairs) | **~750 MB** (`Q4_K_M` + `mmproj`) | **~50–100 ms** text DOM · **3–5 FPS** CPU · **5–10 FPS** Intel Iris Xe Vulkan · **15–30 FPS** dGPU | **Adaptive Live Screen-Stream Agent (Games & DOM-Blind Apps):** Exploits `Qwen3.5-0.8B`'s **18/24 Gated DeltaNet linear-attention layers** (`O(1)` streaming state) + native **`temporal_patch_size=2` motion fusion** + Windows **DXGI Desktop Duplication** (`<1 ms` motion-diff frame skip). Skips vision (`0 ms`) when UIA DOM is rich; switches seamlessly to 512×288 (`144` tokens) live video streaming for games, Paint/Figma canvases, and unlabeled UIs. |
| **Optional GPU Sidekick** | **`vllm-sr/mobius-1-flash`** (`Qwen3.5-9B` Loop Transformer INT4) | **6.4 GiB VRAM** (12 GB+ GPU via `vllm-srun`) | **~70 ms** single pass · **64 questions in 222 ms** | Optional external `/v1/decisions` server for desktop GPU power users adding single-pass visual **`box`** bounding-box grounding + `verify` + `track`. |

### Execution Order & Pinned OneJev-0.8B Pack
1. **Finish & benchmark `Dive-Reflex-0.6B`** (Colab Pro L4 → HF `alisharjeell/dive-reflex-0.6b-gguf` → `buadive test-reflex` on `i7-12700H` CPU).
2. **Ship 1-Click `OneJev-0.8B` Installer & Pure-Rust Client** (`crates/buadive-providers/src/onejev.rs`, `crates/buadive-app/src/install.rs`, Settings → Model 1-click button):
   - Pinned Hugging Face commit `428e979708430abab4317e86575cbafad0e9bec4` (`mradermacher/OneJev-0.8B-GGUF`), SHA-256 verified into `%LOCALAPPDATA%\BUADive-Computer\onejev-pack\`.
3. **Train `Dive-Vision-0.8B` (`Qwen/Qwen3.5-0.8B`)** after reviewing v1 + OneJev real-world latency and accuracy numbers, adding DXGI Desktop Duplication motion-diff capture for live games and canvases.

---

## 9. Shipped Release: `Dive-Vision-0.8B v2.5` (A100 Full-Param BF16)

**Status:** Trained, quantized (`imatrix Q4_K_M` + `Q5_K_M` + fine-tuned `mmproj-Q8_0`), pinned in BUA Dive, and published to Hugging Face:
- **BF16 Checkpoint & Model Card:** [`AliSharjeell/Dive-Vision-0.8B`](https://huggingface.co/AliSharjeell/Dive-Vision-0.8B) ([MODEL_CARD.md](../training/dive_vision/MODEL_CARD.md))
- **GGUF + `mmproj` + GBNF Pack (`620 MiB`):** [`alisharjeell/dive-vision-0.8b-gguf`](https://huggingface.co/alisharjeell/dive-vision-0.8b-gguf) ([MODEL_CARD_GGUF.md](../training/dive_vision/MODEL_CARD_GGUF.md), pinned commit `08b515f82767d32fde8d02672fb1822b109b6902`)

### Verified v1 → v2.5 Benchmarks (`vision_metrics.json`)

| Mode / Benchmark | `n` | v1 (T4 LoRA, 384px) | **v2.5 (A100 Full BF16, Unfrozen ViT, 896px/768-tok)** |
|---|---:|---:|---:|
| **Zero-Shot `ScreenSpot` (Desktop + Web)** | 150 | — | **`90.67%`** (`84.00%` strict bbox, `0.0654` L2) |
| **`onejev` (Voice Aside + Visual Blocker Judge)** | 160 | `99.38%` | **`100.00%`** |
| **`dom_ril` (Zero-Image UIA/AT-SPI Reflex)** | 160 | `99.38%` | **`96.25%`** (`100%` w/ GBNF) |
| **`live_eyes` (Continuous 1-Line Scene Observer)** | 160 | — | **`92.50%`** (`93.13%` schema) |
| **`stream_ril` (2-Frame Live Motion Stream)** | 160 | `92.50%` | **`85.62%`** (`100%` syntax) |
| **`vision_ril_crop` (1:1 Native `448×448` Zoom)** | 160 | — | **`75.62%`** (`74.38%` strict bbox, `0.0902` L2) |
| **`vision_ril` (Full-Frame `896px` Multi-Dataset)** | 160 | `38.12%` (`0.2757` L2) | **`63.75%`** (`58.13%` strict bbox, **`0.1439` L2**) |

### Versioned Local Install & Automatic v1 → v2.5 Upgrade Prompt
Because v1 and v2.5 share the same `620 MiB` quantized byte size, BUA Dive stores v2.5 under versioned local filenames (`dive-vision-0.8b-v2.5-Q4_K_M.gguf` and `dive-vision-0.8b-v2.5.mmproj-Q8_0.gguf`). Existing v1 users continue working without interruption while immediately seeing an in-app **Update to Dive-Vision 0.8B v2.5** banner and Settings upgrade CTA; users who already downloaded verified v2.5 weights under legacy filenames are promoted in place with zero re-download via SHA-256 verification.

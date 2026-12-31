---
language:
- en
license: apache-2.0
library_name: transformers
pipeline_tag: image-text-to-text
base_model:
- OmniJev/OneJev-0.8B
- Qwen/Qwen3.5-0.8B
tags:
- computer-use
- gui-grounding
- vision-language-model
- desktop-agent
- bua-dive
- qwen3_5
- gguf
- real-time
- multimodal
datasets:
- osunlp/Mind2Web
- agentsea/wave-ui
- showlab/ShowUI-desktop
- OS-Copilot/OS-Atlas-data
- rootsautomation/ScreenSpot
metrics:
- accuracy
model-index:
- name: Dive-Vision-0.8B v2.5
  results:
  - task:
      type: visual-grounding
      name: GUI Element Grounding (Zero-Shot)
    dataset:
      name: ScreenSpot (Desktop + Web, n=150)
      type: rootsautomation/ScreenSpot
    metrics:
    - name: Stage-1 Hit Accuracy
      type: accuracy
      value: 90.67
    - name: Stage-1 Strict BBox Accuracy
      type: accuracy
      value: 84.00
    - name: Stage-1 Mean L2 Error
      type: mean_l2
      value: 0.0654
  - task:
      type: image-text-to-text
      name: Multi-Mode Desktop Reflex & Observer
    dataset:
      name: BUA Dive v2.5 Held-Out Evaluation Suite (n=160 per mode)
      type: custom
    metrics:
    - name: OneJev Voice + Visual Judge Accuracy
      type: accuracy
      value: 100.00
    - name: UIA/AT-SPI DOM RIL Accuracy
      type: accuracy
      value: 96.25
    - name: Live Eyes Scene Observer Accuracy
      type: accuracy
      value: 92.50
    - name: 2-Frame Live Motion Stream RIL Accuracy
      type: accuracy
      value: 85.62
    - name: 1:1 Native 448x448 Foveated Crop Accuracy
      type: accuracy
      value: 75.62
    - name: Full-Frame 896px Multi-Dataset Grounding Accuracy
      type: accuracy
      value: 63.75
---

# Dive-Vision-0.8B v2.5

**Dive-Vision-0.8B v2.5** is an ultra-fast, 0.8B-parameter multimodal desktop-agent vision & reflex model powering **[BUA Dive](https://github.com/AliSharjeell/BUADive)** — an open-source, pure-Rust real-time computer-use agent.

Trained via **full-parameter BF16 fine-tuning with an unfrozen vision encoder on NVIDIA A100**, v2.5 replaces five separate components (DOM reflex, pixel grounder, 2-frame game/motion controller, voice/visual judge, and continuous screen observer) with **one single `620 MiB` local GGUF + `mmproj` model** that runs completely offline on laptop CPUs and integrated GPUs (Vulkan / Metal).

- **BF16 Weights (this repo):** [`AliSharjeell/Dive-Vision-0.8B`](https://huggingface.co/AliSharjeell/Dive-Vision-0.8B)
- **Quantized GGUF + Fine-Tuned `mmproj` + GBNF:** [`alisharjeell/dive-vision-0.8b-gguf`](https://huggingface.co/alisharjeell/dive-vision-0.8b-gguf)
- **Training & Export Code:** [`AliSharjeell/BUADive/tree/main/training/dive_vision`](https://github.com/AliSharjeell/BUADive/tree/main/training/dive_vision)
- **Base Model:** [`OmniJev/OneJev-0.8B`](https://huggingface.co/OmniJev/OneJev-0.8B) (Apache-2.0, built on [`Qwen/Qwen3.5-0.8B`](https://huggingface.co/Qwen/Qwen3.5-0.8B))

---

## Highlights & What Changed in v2.5 (vs v1)

| Capability | v1 (`0356c51e`) | **v2.5 (`c097f7eb` / `08b515f8`)** | Delta |
|---|---|---|---|
| **Training Hardware & Method** | T4 FP16 LoRA (`r=32`), frozen ViT | **A100 Full-Parameter BF16, Unfrozen ViT (`0.35×` LR)** | Full vision adaptation |
| **Visual Resolution Cap** | `384 px` (~144 vision tokens) | **`896 px` / `768` vision tokens + `1:1` native `448×448` foveated crops** | **4.7× more pixels** |
| **Zero-Shot `ScreenSpot` (Desktop + Web, `n=150`)** | *Not supported* | **`90.67%` hit** (`84.00%` strict bbox, `0.0654` L2) | **NEW — 90.7% blind grounding** |
| **OneJev Voice & Visual Blocker Judge (`n=160`)** | `99.38%` | **`100.00%`** (`100.0%` syntax) | **+0.62 pp** |
| **Continuous `[LIVE EYES]` Observer (`n=160`)** | *Not supported* | **`92.50%`** (`93.13%` schema) | **NEW Mode E** |
| **1:1 Native `448×448` Foveated Zoom (`n=160`)** | *Not supported* | **`75.62%`** (`74.38%` strict bbox, `0.0902` L2) | **NEW Stage-2 Zoom** |
| **Full-Frame Multi-Dataset Grounding (`n=160`)** | `38.12%` (`0.2757` L2) | **`63.75%`** (`58.13%` strict bbox, **`0.1439` L2**) | **+25.63 pp, 1.9× lower L2** |
| **UIA/AT-SPI DOM RIL Reflex (`n=160`)** | `99.38%` | **`96.25%`** (`98.12%` raw / `100%` w/ GBNF) | Zero-think single-line RIL |
| **2-Frame Live Motion Stream (`n=160`)** | `92.50%` | **`85.62%`** (`100.0%` syntax) | Native `temporal_patch_size=2` |

> **Important for BUA Dive v5.0 users:** `Dive-Vision-0.8B v2.5` is a ground-up A100 full-parameter upgrade over v1. BUA Dive automatically detects legacy v1 packs on disk and prompts a 1-click upgrade to the versioned **`Dive-Vision-0.8B v2.5`** pack (`620 MiB`).

---

## Benchmarks (Full Evaluation Breakdown)

All metrics are measured directly from the final released BF16 checkpoint ([`vision_metrics.json`](https://huggingface.co/AliSharjeell/Dive-Vision-0.8B/blob/main/vision_metrics.json)) using exact deterministic parsers & bounding-box hit checks (`training/dive_vision/train_dive_vision.py`):

| Benchmark / Mode | Samples (`n`) | Primary Accuracy | Strict BBox | Syntax Valid | Mean L2 Error |
|---|---:|---:|---:|---:|---:|
| **`ScreenSpot` Desktop + Web (Zero-Shot, Stage-1)** | 150 | **90.67%** | **84.00%** | 100.0% | **0.0654** |
| **`ScreenSpot` Desktop + Web (Zero-Shot, Stage-2 Foveated)** | 150 | **87.33%** | **82.67%** | 100.0% | **0.0753** |
| **`onejev` (Voice Aside + Visual Blocker Judge)** | 160 | **100.00%** | — | 100.0% | — |
| **`dom_ril` (Zero-Image UIA/AT-SPI DOM Reflex)** | 160 | **96.25%** | — | 98.12%* | — |
| **`live_eyes` (Continuous 1-Line Scene Observer)** | 160 | **92.50%** | — | 93.13% | — |
| **`stream_ril` (2-Frame Live DXGI Motion/Game Stream)** | 160 | **85.62%** | — | 100.0% | — |
| **`vision_ril_crop` (1:1 Native `448×448` Foveated Crop)** | 160 | **75.62%** | **74.38%** | 100.0% | **0.0902** |
| **`vision_ril` (Full-Frame `896px` Hard Multi-Dataset Val)** | 160 | **63.75%** | **58.13%** | 100.0% | **0.1439** |
| **`foveated_2stage_val` (Unresized Hard Val, Stage-1 → Stage-2)** | 120 | 54.17% → 53.33% | **49.17% → 52.50%** | 100.0% | 0.2179 → **0.2158** |

*\*`100.0%` valid syntax at inference when paired with the shipped `dive_vision_ril.gbnf` grammar and forced `«` prefill in `llama-server`.*

---

## Architecture & 5 Unified Operating Modes

Built on **`Qwen3_5ForConditionalGeneration` (~0.8B parameters)**:
- **Hybrid Linear + Full Attention LM (24 layers):** 18 **Gated DeltaNet** linear-attention layers + 6 full-attention layers (`full_attention_interval = 4`, `hidden_size = 1024`, `intermediate_size = 3584`, `8` query heads / `2` KV heads, `head_dim = 256`, `262,144` context window, interleaved MRoPE). Linear-attention layers keep memory flat and CPU/iGPU decode fast.
- **Unfrozen 12-Layer ViT + Spatial/Temporal Merger:** `hidden_size = 768`, `patch_size = 16`, `spatial_merge_size = 2` (effective `32×32` px per vision token), `temporal_patch_size = 2` for native multi-frame motion understanding, projected to `1024`.
- **Zero-Think Assistant Prefill:** Every mode suppresses `<think>` chains using an empty `<think>\n\n</think>\n` prefill (plus forced `«` for RIL modes), so token #1 is immediately the action verb or decision letter.

### The 5 Operating Modes

1. **Mode A — `dom_ril` (Zero-Image Accessibility DOM Reflex):** Reads BUA Dive's compact UIA/AT-SPI tree + streaming voice partial (`SPEECH[partial|final]`) and emits one strict RIL command (`«click!e4>type!"MrBeast">key!return»`, `«switch!"github"»`, `«confirm!click,e9»`, or `«escalate!vision|plan,"..."»`).
2. **Mode B — `vision_ril` & `vision_ril_crop` (High-Res + Foveated Visual Grounding):** Predicts integer `0..1000` image-normalized coordinates (`«click!x,y»`, `«dbl!x,y»`, `«rclick!x,y»`, `«annotate!x,y»`) directly from `896px` full-screen views and `1:1` native `448×448` foveated zoom crops on HiDPI/4K monitors (`>1600×1050`). Enforces non-destructive `annotate!x,y` when asked to highlight/point without clicking.
3. **Mode C — `stream_ril` (2-Frame Live Motion/Game Control):** Processes `[Frame 1 (previous), Frame 2 (current)]` to drive dynamic canvases, loading transitions, and real-time games.
4. **Mode D — `onejev` (Calibrated Single-Token Judge):** Preserves 100% compatibility with `OmniJev/OneJev-0.8B`'s `qev-labels-v2` prompt (`A. yes / B. no`), enabling 1-token `n_probs` calibrated confidence scoring for offline voice-aside filtering and visual post-action verification.
5. **Mode E — `live_eyes` (Continuous Real-Time Scene Observer):** Emits one ultra-compact factual line (`<= 35` words):
   ```text
   VIEW: <active page/app/view> | VISIBLE: <key visual controls, overlays, modals, canvases, or badges> | STATE: <ready|loading|popup|blocked>
   ```
   Injected continuously into BUA Dive's cloud planner so any cloud LLM (Codex, Antigravity, Claude, Gemini, OpenAI) stays visually grounded without sending full screenshots every turn.

---

## Training Details

- **Initialization:** `OmniJev/OneJev-0.8B` (preserving calibrated single-letter judge capability while upgrading vision & RIL)
- **Hardware & Precision:** NVIDIA A100, **full-parameter BF16** (`torch.bfloat16`), **unfrozen ViT**
- **Optimization:** AdamW (`weight_decay = 0.01`), cosine decay with warmup (`min(60, steps // 15)`), gradient clip `1.0`, effective batch size `64`, `2.5` epochs, `max_len = 1280`, `max_vision_tokens = 768` (`max_pixels = 786,432`)
- **Differential Learning Rates:** `4e-5` for LM + multimodal merger; **`1.4e-5` (`0.35×`)** for ViT backbone so fine OCR and spatial patch localization adapt cleanly without catastrophic forgetting
- **Loss Masking:** Exact cross-entropy masked strictly to assistant completion tokens (`label != -100`)
- **Dataset Mix (`training/dive_vision/build_vision_dataset.py`):**
  - Real GUI grounding (`896px` + jittered `1:1` native `448×448` crops): **Wave-UI** (`12,000`), **ShowUI-Desktop** (`6,500`), **OS-Atlas Desktop** (`2,400` unpacked screens)
  - Accessibility DOM & Web trajectories: **Mind2Web** (`3,500`) + BUA Dive UIA/AT-SPI real-trace & synthetic RIL (`7,500`)
  - Live stream & highlight scenes: 2-frame motion pairs (`3,200`), GitHub highlight/annotate scenes (`1,200`), Chess visual scenes (`900`)
  - OneJev & Live Eyes supervision: Voice aside gating (`2,800`), visual completion/blocker verification (`2,600`), popup/captcha/login/loading Live Eyes states (`2,000`) + paired real-screen scene summaries

---

## Usage

### 1. In BUA Dive (Recommended — 1-Click Offline Install)
Open **BUA Dive → Settings → Model**, toggle **Ultra-fast mode** (or click **Install v2.5** / **Update to v2.5** under **Local models**). BUA Dive downloads the SHA-256-verified `620 MiB` GGUF pack + `llama-server` automatically and runs all 5 modes locally via Vulkan/Metal/CPU.

### 2. Local Inference via `llama.cpp` (`llama-server`)
See [`alisharjeell/dive-vision-0.8b-gguf`](https://huggingface.co/alisharjeell/dive-vision-0.8b-gguf) for `Q4_K_M`, `Q5_K_M`, fine-tuned `mmproj-Q8_0`, and `dive_vision_ril.gbnf`:

```bash
llama-server \
  -m dive-vision-0.8b-Q4_K_M.gguf \
  --mmproj dive-vision-0.8b.mmproj-Q8_0.gguf \
  --image-min-tokens 64 --image-max-tokens 768 \
  --ctx-size 6144 --parallel 1 -fa on -ngl 99 --port 8080
```

### 3. PyTorch / `transformers` (BF16)

```python
import torch
from PIL import Image
from transformers import AutoModelForImageTextToText, AutoProcessor

model_id = "AliSharjeell/Dive-Vision-0.8B"
processor = AutoProcessor.from_pretrained(
    model_id,
    min_pixels=64 * 32 * 32,
    max_pixels=768 * 32 * 32,
    trust_remote_code=True,
)
model = AutoModelForImageTextToText.from_pretrained(
    model_id,
    dtype=torch.bfloat16,
    device_map="auto",
    trust_remote_code=True,
)

image = Image.open("screenshot.png").convert("RGB")
messages = [
    {
        "role": "system",
        "content": (
            "RIL visual reflex. Coordinates x,y are integers 0..1000 normalized to the image. "
            "Never click when asked to highlight/show/annotate — use annotate!x,y. "
            "Emit ONLY one «...» command. Never think or explain.\n"
            'Verbs: click!x,y | dbl!x,y | rclick!x,y | annotate!x,y | type!"txt" | key!combo | '
            'scroll!dir,n | open!"url" | app!"name" | switch!"target" | confirm!act | '
            'wait_speech! | noop! | stop! | escalate!plan,"why" | done!"msg"'
        ),
    },
    {
        "role": "user",
        "content": [
            {"type": "image"},
            {"type": "text", "text": 'SPEECH[final]: "click the Star button"'},
        ],
    },
]

prompt = (
    processor.apply_chat_template(messages, tokenize=False, add_generation_prompt=True)
    + "<think>\n\n</think>\n«"
)
inputs = processor(text=[prompt], images=[image], return_tensors="pt").to(model.device)
with torch.inference_mode():
    out = model.generate(**inputs, max_new_tokens=24, do_sample=False)
reply = "«" + processor.tokenizer.decode(out[0][inputs["input_ids"].shape[1]:], skip_special_tokens=True)
print(reply)  # e.g. «click!742,118»
```

---

## Limitations & Safety

- **System-1 Specialist, Not a General Chatbot:** Dive-Vision-0.8B v2.5 is optimized strictly for desktop grounding, RIL commands, voice/visual gating, and 1-line scene observation. For multi-step planning, coding, or writing, it emits `«escalate!plan,"..."»` to hand off to a cloud planner.
- **Consequential Action Guardrails:** Always pair local RIL outputs with a host-side consent gate (such as BUA Dive's `consent.rs`) before executing destructive or external-effect actions (sending messages, purchases, file deletion).
- **Ultra-Tiny 4K Controls:** On displays larger than `1600×1050`, use BUA Dive's 2-stage foveated zoom crop (`448×448` native 1:1 tile) around the Stage-1 prediction for maximum precision.

## Citation

```bibtex
@misc{dive_vision_0_8b_v25,
  title  = {Dive-Vision-0.8B v2.5: Unified 5-Mode Real-Time Desktop Vision, Live Eyes, and RIL Reflex Model},
  author = {Ali Sharjeel and BUA Dive Contributors},
  year   = {2026},
  url    = {https://huggingface.co/AliSharjeell/Dive-Vision-0.8B}
}
```

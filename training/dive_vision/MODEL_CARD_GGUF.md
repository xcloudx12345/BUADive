---
language:
- en
license: apache-2.0
library_name: gguf
pipeline_tag: image-text-to-text
base_model:
- AliSharjeell/Dive-Vision-0.8B
- OmniJev/OneJev-0.8B
- Qwen/Qwen3.5-0.8B
tags:
- gguf
- llama.cpp
- computer-use
- gui-grounding
- vision-language-model
- desktop-agent
- bua-dive
- qwen3_5
- real-time
- imatrix
---

# Dive-Vision-0.8B v2.5 (GGUF + Fine-Tuned `mmproj`)

Domain-`imatrix` quantized **GGUF** weights, fine-tuned **Q8_0 multimodal vision projector (`mmproj`)**, and **GBNF grammar** for **[`AliSharjeell/Dive-Vision-0.8B`](https://huggingface.co/AliSharjeell/Dive-Vision-0.8B) v2.5** — the unified 5-mode offline desktop vision, Live Eyes, and RIL reflex model for **[BUA Dive](https://github.com/AliSharjeell/BUADive)**.

- **Full BF16 Model & Technical Details:** [`AliSharjeell/Dive-Vision-0.8B`](https://huggingface.co/AliSharjeell/Dive-Vision-0.8B)
- **Desktop App (1-Click Install):** [`AliSharjeell/BUADive`](https://github.com/AliSharjeell/BUADive)
- **Pinned v2.5 Revision:** `08b515f82767d32fde8d02672fb1822b109b6902`

---

## Quantized Files & Verified SHA-256 Manifest (`v2.5`)

Quantized with **`llama-imatrix`** (64 domain calibration chunks covering DOM RIL + OneJev + Live Eyes prompts to protect RIL syntax delimiters `« ! > »` and coordinate tokens) using upstream `llama.cpp`:

| File | Quant / Type | Size | SHA-256 | Role |
|---|---|---:|---|---|
| `dive-vision-0.8b-Q4_K_M.gguf` | **Q4_K_M (`imatrix`)** | **509.9 MiB** (`534,707,392` B) | `8c5473ac40cb8e18301ec347b6fadd922fba990cfc8057bc2a7e62ae0fa75c56` | **Default BUA Dive Ultra-Fast pack** |
| `dive-vision-0.8b-Q5_K_M.gguf` | **Q5_K_M (`imatrix`)** | **553.9 MiB** (`580,787,392` B) | `94e47c908b7b3e88c69db356962ff29bcdd9f98cf8d7000274da514f02c5c095` | Higher-precision optional quant |
| `dive-vision-0.8b.mmproj-Q8_0.gguf` | **Q8_0 Vision Projector** | **110.6 MiB** (`115,923,136` B) | `833083ec46616f7ea99d37dde723c4ccfbb01912623f450ec91c9d37a7c15281` | **Required** fine-tuned unfrozen ViT + merger |
| `dive_vision_ril.gbnf` | GBNF Grammar | `1.3 KiB` (`1,336` B) | `01a4677b990a95a840b891a2aaed4a3476f0e0f471175ed41f62880ef9cad5c3` | Guarantees `100%` valid RIL syntax |

**Total default download size (`Q4_K_M` + `mmproj-Q8_0` + `GBNF`):** **`620 MiB`** (`~650.6 MB`).

> **Upgrading from v1?** Both v1 (`0356c51e`) and v2.5 (`08b515f8`) share the same compact `620 MiB` file size, but v2.5 is a **full-parameter A100 BF16 retrain with an unfrozen ViT** (+25.6 pp full-frame grounding, **90.7% zero-shot ScreenSpot**, and brand-new **`[LIVE EYES]`** mode). Always check the SHA-256 above — BUA Dive automatically detects legacy v1 packs and prompts a 1-click upgrade to **`Dive-Vision 0.8B v2.5`**.

---

## v2.5 vs v1 Benchmark Summary

Evaluated directly on the released v2.5 checkpoint ([`vision_metrics.json`](https://huggingface.co/alisharjeell/dive-vision-0.8b-gguf/blob/main/vision_metrics.json)):

| Benchmark / Mode | `n` | v1 (`0356c51e`) | **v2.5 (`08b515f8`)** | Notes |
|---|---:|---:|---:|---|
| **Zero-Shot `ScreenSpot` (Desktop + Web)** | 150 | — | **`90.67%`** (`84.00%` strict bbox, `0.0654` L2) | Unfrozen ViT @ `768` vision tokens |
| **`onejev` (Voice Aside + Visual Blocker Judge)** | 160 | `99.38%` | **`100.00%`** | Single-token `n_probs` calibrated |
| **`dom_ril` (Zero-Image UIA/AT-SPI Reflex)** | 160 | `99.38%` | **`96.25%`** | `100%` syntax w/ `dive_vision_ril.gbnf` |
| **`live_eyes` (Continuous Scene Observer)** | 160 | — | **`92.50%`** (`93.13%` schema) | **NEW** 1-line `VIEW \| VISIBLE \| STATE` |
| **`stream_ril` (2-Frame Live Motion Stream)** | 160 | `92.50%` | **`85.62%`** (`100%` syntax) | Native `temporal_patch_size=2` |
| **`vision_ril_crop` (1:1 Native `448×448` Zoom)** | 160 | — | **`75.62%`** (`74.38%` strict, `0.0902` L2) | **NEW** Stage-2 foveated precision |
| **`vision_ril` (Full-Frame `896px` Multi-Dataset)** | 160 | `38.12%` (`0.2757` L2) | **`63.75%`** (`58.13%` strict, **`0.1439` L2**) | **+25.63 pp** hit, **1.9×** lower L2 |

---

## Running with `llama-server`

Requires a `llama.cpp` build with **`qwen3_5` + multimodal (`mtmd`)** support:

```bash
llama-server \
  -m dive-vision-0.8b-Q4_K_M.gguf \
  --mmproj dive-vision-0.8b.mmproj-Q8_0.gguf \
  --image-min-tokens 64 \
  --image-max-tokens 768 \
  --host 127.0.0.1 \
  --port 8080 \
  --ctx-size 6144 \
  --parallel 1 \
  -fa on \
  -ngl 99 \
  --no-webui
```

*(Pass `-ngl 0` for pure-CPU execution, or `-ngl 99` to offload onto Vulkan iGPU / Apple Metal / CUDA.)*

### Example: Zero-Think Visual Grounding Request (`/completion`)

```json
{
  "prompt": {
    "prompt_string": "<|im_start|>system\nRIL visual reflex. Coordinates x,y are integers 0..1000 normalized to the image. Never click when asked to highlight/show/annotate — use annotate!x,y. Emit ONLY one «...» command. Never think or explain.\nVerbs: click!x,y | dbl!x,y | rclick!x,y | annotate!x,y | type!\"txt\" | key!combo | scroll!dir,n | open!\"url\" | app!\"name\" | switch!\"target\" | confirm!act | wait_speech! | noop! | stop! | escalate!plan,\"why\" | done!\"msg\"<|im_end|>\n<|im_start|>user\n<__media__>\nSPEECH[final]: \"highlight how many stars it has\"<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n«",
    "multimodal_data": ["<BASE64_JPEG_OR_PNG>"]
  },
  "n_predict": 24,
  "temperature": 0.0,
  "stop": ["»", "<|im_end|>"]
}
```

### Example: Continuous `[LIVE EYES]` Request (`/completion`)

```json
{
  "prompt": {
    "prompt_string": "<|im_start|>system\nYou are BUA Dive's fast local visual observer. Describe the live desktop screen in ONE concise factual line (<=35 words, no markdown, no reasoning): VIEW: <active page/app/view> | VISIBLE: <key visual controls, overlays, modals, canvases, or badges> | STATE: <ready|loading|popup|blocked>.<|im_end|>\n<|im_start|>user\n<__media__>\nWIN: \"GitHub\"\nGOAL: \"check stars and releases\"<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n",
    "multimodal_data": ["<BASE64_JPEG_OR_PNG>"]
  },
  "n_predict": 64,
  "temperature": 0.0,
  "stop": ["<|im_end|>", "\n\n"]
}
```

---

## One-Click Install in BUA Dive

Inside **[BUA Dive](https://github.com/AliSharjeell/BUADive)**:
1. Open **Settings → Model**.
2. Enable **Ultra-fast mode** or click **Install v2.5** / **Update to v2.5** under **Local models**.
3. BUA Dive automatically downloads `dive-vision-0.8b-v2.5-Q4_K_M.gguf`, `dive-vision-0.8b-v2.5.mmproj-Q8_0.gguf`, and `dive_vision_ril.gbnf` into `%LOCALAPPDATA%\BUADive-Computer\vision-pack\` (or macOS/Linux equivalent) with 6-way parallel range downloading and strict SHA-256 verification.

## License

Apache 2.0 — inherited from [`OmniJev/OneJev-0.8B`](https://huggingface.co/OmniJev/OneJev-0.8B) and [`Qwen/Qwen3.5-0.8B`](https://huggingface.co/Qwen/Qwen3.5-0.8B).

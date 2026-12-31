"""Unified 5-mode high-res BF16 Multimodal SFT trainer for Dive-Vision-0.8B v2 (Qwen3.5-0.8B).

Initialized from Apache-2.0 `OmniJev/OneJev-0.8B` (Qwen3_5ForConditionalGeneration):
- Trains at FULL 768-vision-token resolution (`max_pixels = 768 * 32 * 32 = 786,432` px), matching
  `crates/buadive-providers/src/onejev.rs` (`--image-max-tokens 768`) 1:1!
- Unfreezes the full ViT vision encoder on A100/L4 BF16 with differential LR (`ViT = 0.35 * lr`,
  `merger + LM = 1.0 * lr`) so spatial patch features learn crisp small-text OCR & exact pixel coords!
- Exact masked lm_head cross-entropy strictly on assistant completion tokens (`label != -100`) +
  asynchronous CPU prefetching so A100 stays pegged near 100% utilization.
- Evaluates ALL 5 modes + End-to-End 2-Stage Foveated Grounding (`480p -> 448x448 1:1 zoom`) +
  Zero-Shot `rootsautomation/ScreenSpot` Desktop & Web!
"""

from __future__ import annotations

import argparse
import concurrent.futures
import json
import math
import os
import random
import time
from collections import defaultdict
from pathlib import Path
from typing import Any

import torch
from PIL import Image
from transformers import (
    AutoModelForImageTextToText,
    AutoProcessor,
    get_cosine_schedule_with_warmup,
)

from vision_schema import (
    VISION_RIL_SYSTEM,
    parse_ril,
    parse_xy,
    score_live_eyes,
    score_visual_grounding,
)


def load_jsonl(path: Path) -> list[dict[str, Any]]:
    if not path.exists():
        return []
    with path.open("r", encoding="utf-8") as f:
        return [json.loads(line) for line in f if line.strip()]


def build_chat_messages(row: dict[str, Any]) -> list[dict[str, Any]]:
    user_text = row["user"]
    images = row.get("images") or []
    if not images:
        content: Any = user_text
    else:
        parts = user_text.split("<image>")
        content = []
        for idx, chunk in enumerate(parts):
            if chunk:
                content.append({"type": "text", "text": chunk})
            if idx < len(images):
                content.append({"type": "image"})
        if len(parts) - 1 < len(images):
            for _ in range(len(images) - (len(parts) - 1)):
                content.insert(0, {"type": "image"})
    return [
        {"role": "system", "content": row["system"]},
        {"role": "user", "content": content},
    ]


def assistant_prefix_and_completion(row: dict[str, Any]) -> tuple[str, str]:
    """Exact Qwen3.5 / OneJev / Live Eyes non-thinking assistant prefill matching `onejev.rs`!"""
    mode = row["mode"]
    if mode == "onejev":
        return "<think>\n\n</think>\n\n", row["target"] + "<|im_end|>"
    if mode == "live_eyes":
        return "<think>\n\n</think>\n", row["target"] + "<|im_end|>"
    target = row["target"]
    assert target.startswith("«"), target
    return "<think>\n\n</think>\n«", target[1:] + "<|im_end|>"


def estimate_row_length(r: dict[str, Any]) -> int:
    mode = r.get("mode", "")
    n_imgs = len(r.get("images") or [])
    if n_imgs == 0:
        img_toks = 0
    elif mode == "vision_ril_crop":
        img_toks = 220
    elif mode == "stream_ril":
        img_toks = 160 * n_imgs
    else:
        img_toks = 460 * n_imgs
    return (
        len(r.get("system", "")) + len(r.get("user", "")) + len(r.get("target", ""))
    ) // 4 + img_toks


def build_length_grouped_microbatches(
    rows: list[dict[str, Any]],
    batch_size: int,
    seed: int,
) -> list[list[dict[str, Any]]]:
    """Packs uniform-length microbatches while keeping optimizer steps mode-balanced."""
    rng = random.Random(seed)
    idxs = list(range(len(rows)))
    rng.shuffle(idxs)
    lengths = [estimate_row_length(r) for r in rows]
    mega = max(batch_size * 32, 128)
    microbatches: list[list[dict[str, Any]]] = []
    for start in range(0, len(idxs), mega):
        chunk = idxs[start : start + mega]
        chunk.sort(key=lambda i: lengths[i])
        for j in range(0, len(chunk), batch_size):
            mb = [rows[k] for k in chunk[j : j + batch_size]]
            if len(mb) == batch_size:
                microbatches.append(mb)
    rng.shuffle(microbatches)
    return microbatches


class DiveVisionCollator:
    def __init__(self, processor, data_dir: Path, max_len: int = 1280):
        self.processor = processor
        self.tokenizer = processor.tokenizer
        self.data_dir = data_dir
        self.max_len = max_len
        self.pad_id = self.tokenizer.pad_token_id
        if self.pad_id is None:
            self.pad_id = self.tokenizer.eos_token_id
        self.eos_id = self.tokenizer.convert_tokens_to_ids("<|im_end|>")
        if self.eos_id is None or self.eos_id < 0:
            self.eos_id = self.tokenizer.eos_token_id

    def _encode_single(self, row: dict[str, Any]) -> dict[str, Any]:
        msgs = build_chat_messages(row)
        prefix_tail, comp_text = assistant_prefix_and_completion(row)
        prompt_str = (
            self.processor.apply_chat_template(
                msgs, tokenize=False, add_generation_prompt=True
            )
            + prefix_tail
        )
        prompt_str = prompt_str.replace(
            "<think>\n\n</think>\n\n<think>\n\n</think>\n", "<think>\n\n</think>\n"
        )
        full_str = prompt_str + comp_text

        rel_imgs = row.get("images") or []
        pil_imgs = [Image.open(self.data_dir / p).convert("RGB") for p in rel_imgs] if rel_imgs else None

        enc_full = self.processor(
            text=[full_str],
            images=pil_imgs,
            return_tensors="pt",
            padding=False,
        )
        comp_ids = self.tokenizer(comp_text, add_special_tokens=False)["input_ids"]
        n_comp = max(1, len(comp_ids))

        ids = enc_full["input_ids"][0]
        mm_types = (
            enc_full["mm_token_type_ids"][0]
            if "mm_token_type_ids" in enc_full and enc_full["mm_token_type_ids"] is not None
            else torch.zeros_like(ids)
        )
        if ids.shape[0] > self.max_len and pil_imgs is None:
            keep_head = self.max_len - n_comp
            ids = torch.cat([ids[:keep_head], ids[-n_comp:]], dim=0)
            mm_types = torch.zeros_like(ids)

        labels = torch.full_like(ids, -100)
        labels[-n_comp:] = ids[-n_comp:]

        out: dict[str, Any] = {
            "input_ids": ids,
            "attention_mask": torch.ones_like(ids),
            "labels": labels,
            "mm_token_type_ids": mm_types,
        }
        if "pixel_values" in enc_full and enc_full["pixel_values"] is not None:
            out["pixel_values"] = enc_full["pixel_values"]
        if "image_grid_thw" in enc_full and enc_full["image_grid_thw"] is not None:
            out["image_grid_thw"] = enc_full["image_grid_thw"]
        return out

    def __call__(self, batch: list[dict[str, Any]]) -> dict[str, torch.Tensor]:
        items = [self._encode_single(r) for r in batch]
        max_l = max(x["input_ids"].shape[0] for x in items)
        max_l = ((max_l + 63) // 64) * 64

        bs = len(items)
        input_ids = torch.full((bs, max_l), self.pad_id, dtype=torch.long)
        attention_mask = torch.zeros((bs, max_l), dtype=torch.long)
        labels = torch.full((bs, max_l), -100, dtype=torch.long)
        mm_token_type_ids = torch.zeros((bs, max_l), dtype=torch.long)
        pv_list = []
        grid_list = []

        for i, it in enumerate(items):
            L = it["input_ids"].shape[0]
            input_ids[i, :L] = it["input_ids"]
            attention_mask[i, :L] = it["attention_mask"]
            labels[i, :L] = it["labels"]
            mm_token_type_ids[i, :L] = it["mm_token_type_ids"]
            if "pixel_values" in it:
                pv_list.append(it["pixel_values"])
            if "image_grid_thw" in it:
                grid_list.append(it["image_grid_thw"])

        collated: dict[str, torch.Tensor] = {
            "input_ids": input_ids,
            "attention_mask": attention_mask,
            "labels": labels,
            "mm_token_type_ids": mm_token_type_ids,
        }
        if pv_list:
            collated["pixel_values"] = torch.cat(pv_list, dim=0)
        if grid_list:
            collated["image_grid_thw"] = torch.cat(grid_list, dim=0)
        return collated


def compute_masked_loss(model, batch: dict[str, torch.Tensor], autocast_dtype: torch.dtype) -> torch.Tensor:
    """Exact cross-entropy strictly on assistant completion tokens (`label != -100`)."""
    raw = model.get_base_model() if hasattr(model, "get_base_model") else model
    base_model = raw.model if hasattr(raw, "model") else raw
    labels = batch["labels"]
    model_inputs = {k: v for k, v in batch.items() if k != "labels"}
    with torch.amp.autocast("cuda", dtype=autocast_dtype):
        outputs = base_model(**model_inputs, use_cache=False)
        hidden = outputs.last_hidden_state[:, :-1, :]
        shift_labels = labels[:, 1:]
        valid = shift_labels != -100
        if valid.any():
            logits = raw.lm_head(hidden[valid])
            return torch.nn.functional.cross_entropy(logits.float(), shift_labels[valid])
        return hidden.sum() * 0.0


@torch.no_grad()
def eval_val_loss(
    model,
    collator: DiveVisionCollator,
    val_rows: list[dict[str, Any]],
    batch_size: int,
    autocast_dtype: torch.dtype,
    max_rows: int = 160,
) -> float:
    model.eval()
    subset = val_rows[:max_rows]
    losses = []
    for i in range(0, len(subset), batch_size):
        mb = subset[i : i + batch_size]
        batch = {k: v.to("cuda") for k, v in collator(mb).items()}
        loss = compute_masked_loss(model, batch, autocast_dtype)
        losses.append(float(loss.item()))
    model.train()
    return sum(losses) / max(1, len(losses))


@torch.no_grad()
def infer_single_vision_point(
    model,
    processor,
    pil_img: Image.Image,
    instruction: str,
    eos_ids: list[int],
) -> tuple[str, tuple[int, int] | None]:
    """Runs Mode B greedy grounding on one PIL image and returns `(pred_ril, (x, y)_0_1000)`."""
    msgs = [
        {"role": "system", "content": VISION_RIL_SYSTEM},
        {
            "role": "user",
            "content": [
                {"type": "image"},
                {"type": "text", "text": f'\nSPEECH[final]: "click {instruction}"'},
            ],
        },
    ]
    prompt_str = (
        processor.apply_chat_template(msgs, tokenize=False, add_generation_prompt=True)
        + "<think>\n\n</think>\n«"
    ).replace("<think>\n\n</think>\n\n<think>\n\n</think>\n", "<think>\n\n</think>\n")
    enc = processor(text=[prompt_str], images=[pil_img], return_tensors="pt").to(model.device)
    out = model.generate(
        **enc,
        max_new_tokens=24,
        do_sample=False,
        eos_token_id=eos_ids,
        pad_token_id=processor.tokenizer.pad_token_id or processor.tokenizer.eos_token_id,
    )
    gen = processor.tokenizer.decode(out[0, enc["input_ids"].shape[1]:], skip_special_tokens=True).strip()
    if "»" in gen:
        gen = gen[: gen.index("»") + 1]
    pred_ril = "«" + gen
    steps = parse_ril(pred_ril, allow_missing_open=False)
    if steps and steps[0].verb in ("click", "annotate"):
        return pred_ril, parse_xy(steps[0].arg)
    return pred_ril, None


def resize_for_480p(pil_img: Image.Image, max_edge: int = 896) -> Image.Image:
    img = pil_img.convert("RGB")
    w, h = img.size
    if max(w, h) > max_edge:
        scale = max_edge / float(max(w, h))
        nw = max(32, int(round(w * scale / 32.0) * 32))
        nh = max(32, int(round(h * scale / 32.0) * 32))
        img = img.resize((nw, nh), Image.Resampling.BICUBIC)
    return img


@torch.no_grad()
def eval_foveated_2stage_items(
    model,
    processor,
    items: list[tuple[Image.Image, str, list[int]]],
    eos_ids: list[int],
    crop_side: int = 448,
) -> dict[str, Any]:
    """Exact mirror of `crates/buadive-agent/src/executor.rs::ground_visual_foveated`:
    Stage 1: 480p (`max_edge=896`) -> coarse `(cx, cy)`
    Stage 2: 1:1 native `448x448` crop centered on `(cx, cy)` -> refined `(fx, fy)` mapped back to full image!
    """
    n = 0
    s1_hit = 0
    s1_strict = 0
    s2_hit = 0
    s2_strict = 0
    s1_l2 = 0.0
    s2_l2 = 0.0

    for orig_pil, inst, bbox_norm in items:
        orig_rgb = orig_pil.convert("RGB")
        ow, oh = orig_rgb.size
        gx = (bbox_norm[0] + bbox_norm[2]) // 2
        gy = (bbox_norm[1] + bbox_norm[3]) // 2
        gold_ril = f"«click!{gx},{gy}»"

        # Stage 1: 480p coarse
        img_480 = resize_for_480p(orig_rgb, max_edge=896)
        p1_ril, p1_xy = infer_single_vision_point(model, processor, img_480, inst, eos_ids)
        _, h1, l1 = score_visual_grounding(p1_ril, gold_ril, bbox_norm, strict_bbox=False)
        _, h1s, _ = score_visual_grounding(p1_ril, gold_ril, bbox_norm, strict_bbox=True)
        n += 1
        s1_hit += int(h1)
        s1_strict += int(h1s)
        s1_l2 += l1

        # Stage 2: 1:1 native 448x448 zoom crop centered on Stage-1 prediction (exact `compute_foveated_crop`!)
        p2_ril = p1_ril
        if p1_xy is not None and (ow > 560 or oh > 560):
            px = int(round(p1_xy[0] / 1000.0 * ow))
            py = int(round(p1_xy[1] / 1000.0 * oh))
            cw = min(crop_side, ow)
            ch = min(crop_side, oh)
            cl = max(0, min(ow - cw, px - cw // 2))
            ct = max(0, min(oh - ch, py - ch // 2))
            crop_pil = orig_rgb.crop((cl, ct, cl + cw, ct + ch))
            _, p2_local = infer_single_vision_point(model, processor, crop_pil, inst, eos_ids)
            if p2_local is not None:
                fx_px = cl + p2_local[0] / 1000.0 * cw
                fy_px = ct + p2_local[1] / 1000.0 * ch
                fx_n = max(0, min(1000, int(round(fx_px / max(1, ow) * 1000.0))))
                fy_n = max(0, min(1000, int(round(fy_px / max(1, oh) * 1000.0))))
                p2_ril = f"«click!{fx_n},{fy_n}»"

        _, h2, l2 = score_visual_grounding(p2_ril, gold_ril, bbox_norm, strict_bbox=False)
        _, h2s, _ = score_visual_grounding(p2_ril, gold_ril, bbox_norm, strict_bbox=True)
        s2_hit += int(h2)
        s2_strict += int(h2s)
        s2_l2 += l2

    return {
        "n": n,
        "stage1_acc": round(s1_hit / max(1, n), 4),
        "stage1_strict_bbox": round(s1_strict / max(1, n), 4),
        "stage1_mean_l2": round(s1_l2 / max(1, n), 4),
        "stage2_foveated_acc": round(s2_hit / max(1, n), 4),
        "stage2_foveated_strict_bbox": round(s2_strict / max(1, n), 4),
        "stage2_mean_l2": round(s2_l2 / max(1, n), 4),
    }


@torch.no_grad()
def evaluate_all_modes(
    model,
    processor,
    val_rows: list[dict[str, Any]],
    foveated_rows: list[dict[str, Any]],
    data_dir: Path,
    max_per_mode: int = 160,
    run_screenspot: bool = True,
) -> dict[str, Any]:
    model.eval()
    tokenizer = processor.tokenizer
    stop_id = tokenizer.convert_tokens_to_ids("<|im_end|>")
    eos_ids = [tid for tid in {tokenizer.eos_token_id, stop_id} if tid is not None and tid >= 0]

    by_mode: dict[str, list[dict[str, Any]]] = defaultdict(list)
    for r in val_rows:
        if r["mode"] == "stream_ril" and r.get("category", "").startswith("signal_"):
            by_mode["temporal_signals"].append(r)
        elif len(by_mode[r["mode"]]) < max_per_mode:
            by_mode[r["mode"]].append(r)

    report: dict[str, Any] = {}
    for mode, rows in sorted(by_mode.items()):
        n = 0
        exact_or_hit = 0
        strict_hit = 0
        syntax_ok_cnt = 0
        l2_sum = 0.0
        l2_cnt = 0

        if mode == "temporal_signals":
            from collections import Counter
            from temporal_pairs import score_signal
            counts = Counter()

        for r in rows:
            msgs = build_chat_messages(r)
            prefix_tail, _ = assistant_prefix_and_completion(r)
            prompt_str = (
                processor.apply_chat_template(msgs, tokenize=False, add_generation_prompt=True)
                + prefix_tail
            ).replace("<think>\n\n</think>\n\n<think>\n\n</think>\n", "<think>\n\n</think>\n")

            rel_imgs = r.get("images") or []
            pil_imgs = [Image.open(data_dir / p).convert("RGB") for p in rel_imgs] if rel_imgs else None
            enc = processor(text=[prompt_str], images=pil_imgs, return_tensors="pt").to(model.device)
            max_new = 3 if mode == "onejev" else (52 if mode == "live_eyes" else 32)
            out = model.generate(
                **enc,
                max_new_tokens=max_new,
                do_sample=False,
                eos_token_id=eos_ids,
                pad_token_id=tokenizer.pad_token_id or tokenizer.eos_token_id,
            )
            gen = tokenizer.decode(out[0, enc["input_ids"].shape[1]:], skip_special_tokens=True).strip()
            n += 1
            if mode == "onejev":
                pred_letter = gen[:1].upper()
                syntax_ok_cnt += int(pred_letter in "ABCDE")
                exact_or_hit += int(pred_letter == r["target"].upper())
            elif mode == "live_eyes":
                fmt_ok, st_ok = score_live_eyes(gen, r["target"])
                syntax_ok_cnt += int(fmt_ok)
                exact_or_hit += int(st_ok)
            else:
                if "»" in gen:
                    gen = gen[: gen.index("»") + 1]
                pred_ril = "«" + gen
                if mode in ("vision_ril", "vision_ril_crop"):
                    sok, hit, l2 = score_visual_grounding(pred_ril, r["target"], r.get("bbox_norm"), strict_bbox=False)
                    _, shit, _ = score_visual_grounding(pred_ril, r["target"], r.get("bbox_norm"), strict_bbox=True)
                    syntax_ok_cnt += int(sok)
                    exact_or_hit += int(hit)
                    strict_hit += int(shit)
                    l2_sum += l2
                    l2_cnt += 1
                else:
                    if mode == "temporal_signals":
                        counts.update(score_signal(pred_ril, r["target"]))
                    sok = parse_ril(pred_ril, allow_missing_open=False) is not None
                    syntax_ok_cnt += int(sok)
                    exact_or_hit += int(pred_ril.strip().lower() == r["target"].strip().lower())

        entry: dict[str, Any] = {
            "n": n,
            "acc": round(exact_or_hit / max(1, n), 4),
            "syntax": round(syntax_ok_cnt / max(1, n), 4),
        }
        if l2_cnt > 0:
            entry["strict_bbox"] = round(strict_hit / max(1, n), 4)
            entry["mean_l2"] = round(l2_sum / l2_cnt, 4)
        if mode == "temporal_signals":
            entry["exact_match"] = entry["acc"]
            entry["acc"] = round((counts["hit"] + counts["correct_hold"]) / n, 4)
            entry["outcomes"] = dict(counts)
        report[mode] = entry

    # End-to-End 2-Stage Foveated Grounding on held-out real high-res screenshots
    if foveated_rows:
        print(f"[eval] Running End-to-End 2-Stage Foveated eval on {min(120, len(foveated_rows))} held-out screenshots...", flush=True)
        fov_items = []
        for fr in foveated_rows[:120]:
            p = data_dir / fr["orig_img"]
            if p.exists():
                fov_items.append((Image.open(p), fr["instruction"], fr["bbox_norm"]))
        if fov_items:
            report["foveated_2stage_val"] = eval_foveated_2stage_items(model, processor, fov_items, eos_ids)

    # Zero-shot ScreenSpot Desktop + Web evaluation!
    if run_screenspot:
        try:
            from datasets import load_dataset
            print("[eval] Running ZERO-SHOT rootsautomation/ScreenSpot Desktop+Web 2-stage eval...", flush=True)
            ds = load_dataset("rootsautomation/ScreenSpot", split="test", streaming=True)
            ss_items: list[tuple[Image.Image, str, list[int]]] = []
            for item in ds:
                if len(ss_items) >= 150:
                    break
                src = str(item.get("data_source") or "").lower()
                if src in ("ios", "android"):
                    continue
                img = item.get("image")
                bbox = item.get("bbox")
                inst = str(item.get("instruction") or "").strip()
                if img is None or not bbox or len(bbox) != 4 or not inst:
                    continue
                vals = [float(c) for c in bbox]
                if max(vals) <= 1.05:
                    bn = [max(0, min(1000, int(round(c * 1000.0)))) for c in vals]
                else:
                    w, h = float(img.size[0]), float(img.size[1])
                    # ScreenSpot HF uses [x1, y1, x2, y2] in [0,1] or pixels
                    x1, y1, x2, y2 = vals
                    if x2 <= x1 or y2 <= y1:
                        x2, y2 = x1 + x2, y1 + y2
                    bn = [
                        max(0, min(1000, int(round(x1 / max(1.0, w) * 1000.0)))),
                        max(0, min(1000, int(round(y1 / max(1.0, h) * 1000.0)))),
                        max(0, min(1000, int(round(x2 / max(1.0, w) * 1000.0)))),
                        max(0, min(1000, int(round(y2 / max(1.0, h) * 1000.0)))),
                    ]
                ss_items.append((img, inst, bn))
            if ss_items:
                report["screenspot_desktop_web_zeroshot"] = eval_foveated_2stage_items(
                    model, processor, ss_items, eos_ids
                )
        except Exception as e:
            print(f"[eval] WARN ScreenSpot zero-shot eval skipped: {e}", flush=True)

    return report


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--base-model", default="OmniJev/OneJev-0.8B")
    ap.add_argument("--data-dir", type=Path, default=Path("/content/dive_vision_v2_data"))
    ap.add_argument("--out-dir", type=Path, default=Path("/content/dive_vision_v2_ckpt"))
    ap.add_argument("--epochs", type=float, default=2.5)
    ap.add_argument("--batch-size", type=int, default=8)
    ap.add_argument("--grad-accum", type=int, default=8)
    ap.add_argument("--lr", type=float, default=4e-5)
    ap.add_argument("--vit-lr-mult", type=float, default=0.35)
    ap.add_argument("--max-len", type=int, default=1280)
    ap.add_argument("--max-vision-tokens", type=int, default=768)
    ap.add_argument("--freeze-vision", action="store_true", default=False)
    ap.add_argument("--use-lora", action="store_true", default=False)
    ap.add_argument("--lora-r", type=int, default=32)
    ap.add_argument("--hf-repo", default="")
    args = ap.parse_args()

    os.environ.setdefault("PYTORCH_CUDA_ALLOC_CONF", "expandable_segments:True")
    t0 = time.time()
    gpu_name = torch.cuda.get_device_name(0)
    total_vram_gb = torch.cuda.get_device_properties(0).total_memory / (1024**3)
    cc_major, cc_minor = torch.cuda.get_device_capability(0)
    use_bf16 = torch.cuda.is_bf16_supported() and cc_major >= 8
    use_lora = args.use_lora or (not use_bf16)
    if not use_bf16:
        os.environ["TORCH_COMPILE_DISABLE"] = "1"
        try:
            torch._dynamo.config.disable = True
        except Exception:
            pass

    load_dtype = torch.bfloat16 if use_bf16 else (torch.float16 if use_lora else torch.float32)
    autocast_dtype = torch.bfloat16 if use_bf16 else torch.float16
    max_pixels = args.max_vision_tokens * 32 * 32
    min_pixels = 64 * 32 * 32
    print(
        f"[train_v2] Loading {args.base_model} on {gpu_name} ({total_vram_gb:.1f} GB, sm_{cc_major}{cc_minor}, "
        f"bf16={use_bf16}, lora={use_lora}, freeze_vit={args.freeze_vision}, max_vis_tok={args.max_vision_tokens})...",
        flush=True,
    )

    processor = AutoProcessor.from_pretrained(
        args.base_model,
        min_pixels=min_pixels,
        max_pixels=max_pixels,
        trust_remote_code=True,
    )
    if processor.tokenizer.pad_token_id is None:
        processor.tokenizer.pad_token_id = processor.tokenizer.eos_token_id

    attn_impl = "sdpa"
    if use_bf16:
        try:
            import flash_attn  # noqa: F401
            attn_impl = "flash_attention_2"
        except Exception:
            pass
    print(f"[train_v2] attn_implementation={attn_impl}, max_pixels={max_pixels}", flush=True)

    model = AutoModelForImageTextToText.from_pretrained(
        args.base_model,
        dtype=load_dtype,
        attn_implementation=attn_impl,
        trust_remote_code=True,
    )
    model.config.use_cache = False

    vit_params: list[torch.nn.Parameter] = []
    main_params: list[torch.nn.Parameter] = []

    if use_lora:
        from peft import LoraConfig, get_peft_model
        target_mods = [
            "qkv", "proj",
            "down_proj", "gate_proj", "in_proj_a", "in_proj_b", "in_proj_qkv",
            "in_proj_z", "k_proj", "o_proj", "out_proj", "q_proj", "up_proj", "v_proj",
            "linear_fc1", "linear_fc2",
        ]
        lora_cfg = LoraConfig(
            r=args.lora_r,
            lora_alpha=args.lora_r * 2,
            lora_dropout=0.05,
            target_modules=target_mods,
            bias="none",
        )
        model = get_peft_model(model, lora_cfg)
        model.print_trainable_parameters()
        main_params = [p for p in model.parameters() if p.requires_grad]
    else:
        frozen_cnt, vit_cnt, lm_cnt = 0, 0, 0
        for name, param in model.named_parameters():
            is_vit = ("visual" in name) and ("merger" not in name)
            if is_vit and args.freeze_vision:
                param.requires_grad = False
                frozen_cnt += param.numel()
            elif is_vit:
                param.requires_grad = True
                vit_params.append(param)
                vit_cnt += param.numel()
            else:
                param.requires_grad = True
                main_params.append(param)
                lm_cnt += param.numel()
        print(
            f"[train_v2] Params: frozen_ViT={frozen_cnt/1e6:.1f}M, "
            f"trainable_ViT={vit_cnt/1e6:.1f}M (@ {args.lr * args.vit_lr_mult:.2e}), "
            f"trainable_merger+LM={lm_cnt/1e6:.1f}M (@ {args.lr:.2e})",
            flush=True,
        )

    train_rows = load_jsonl(args.data_dir / "train.jsonl")
    val_rows = load_jsonl(args.data_dir / "val.jsonl")
    fov_rows = load_jsonl(args.data_dir / "val_foveated.jsonl")
    print(f"[train_v2] Loaded train={len(train_rows)}, val={len(val_rows)}, fov_val={len(fov_rows)}", flush=True)

    collator = DiveVisionCollator(processor, args.data_dir, max_len=args.max_len)
    sft_out = args.out_dir / "sft"
    sft_out.mkdir(parents=True, exist_ok=True)
    model.to("cuda")

    # Worst-case VRAM preflight on full-size `args.batch_size` of 480p `vision_ril` rows!
    import gc
    vis_probe = [r for r in train_rows if r["mode"] == "vision_ril"][: args.batch_size]
    if len(vis_probe) < args.batch_size:
        vis_probe = train_rows[: args.batch_size]
    grad_ckpt_enabled = False
    try:
        torch.cuda.reset_peak_memory_stats()
        probe_inputs = {k: v.to("cuda") for k, v in collator(vis_probe).items()}
        print("[train_v2] Worst-case 480p preflight shapes:", {k: tuple(v.shape) for k, v in probe_inputs.items()}, flush=True)
        ploss = compute_masked_loss(model, probe_inputs, autocast_dtype)
        ploss.backward()
        peak_gb = torch.cuda.max_memory_allocated() / (1024**3)
        model.zero_grad(set_to_none=True)
        del probe_inputs, ploss
        gc.collect()
        torch.cuda.empty_cache()
        print(f"[train_v2] Preflight OK! worst-case peak={peak_gb:.1f}/{total_vram_gb:.1f} GB", flush=True)
        if peak_gb > total_vram_gb * 0.68:
            grad_ckpt_enabled = True
    except RuntimeError as e:
        if "out of memory" not in str(e).lower():
            raise
        model.zero_grad(set_to_none=True)
        gc.collect()
        torch.cuda.empty_cache()
        grad_ckpt_enabled = True

    if grad_ckpt_enabled:
        print("[train_v2] Enabling gradient checkpointing for rock-solid VRAM headroom...", flush=True)
        model.gradient_checkpointing_enable()
        if hasattr(model, "enable_input_require_grads"):
            model.enable_input_require_grads()
        torch.cuda.reset_peak_memory_stats()
        probe_inputs = {k: v.to("cuda") for k, v in collator(vis_probe).items()}
        ploss = compute_masked_loss(model, probe_inputs, autocast_dtype)
        ploss.backward()
        peak_gb = torch.cuda.max_memory_allocated() / (1024**3)
        model.zero_grad(set_to_none=True)
        del probe_inputs, ploss
        gc.collect()
        torch.cuda.empty_cache()
        print(f"[train_v2] Grad-ckpt preflight OK! peak={peak_gb:.1f}/{total_vram_gb:.1f} GB", flush=True)

    # Build length-grouped microbatches across epochs
    full_epochs = int(math.floor(args.epochs))
    frac_epoch = max(0.0, args.epochs - full_epochs)
    all_mbs: list[list[dict[str, Any]]] = []
    for ep in range(full_epochs):
        all_mbs.extend(build_length_grouped_microbatches(train_rows, args.batch_size, seed=100 + ep))
    if frac_epoch > 1e-3:
        extra_mbs = build_length_grouped_microbatches(train_rows, args.batch_size, seed=100 + full_epochs)
        all_mbs.extend(extra_mbs[: max(1, int(len(extra_mbs) * frac_epoch))])

    total_steps = max(1, len(all_mbs) // args.grad_accum)
    all_mbs = all_mbs[: total_steps * args.grad_accum]

    param_groups = [{"params": main_params, "lr": args.lr}]
    if vit_params:
        param_groups.append({"params": vit_params, "lr": args.lr * args.vit_lr_mult})
    all_trainable = main_params + vit_params

    optimizer = torch.optim.AdamW(param_groups, weight_decay=0.01)
    scheduler = get_cosine_schedule_with_warmup(
        optimizer,
        num_warmup_steps=min(60, max(10, total_steps // 15)),
        num_training_steps=total_steps,
    )
    scaler = torch.amp.GradScaler("cuda", enabled=not use_bf16)

    print(
        f"[train_v2] Starting pure-PyTorch loop: {total_steps} steps "
        f"({len(all_mbs)} microbatches x bs={args.batch_size}, ga={args.grad_accum}, lr={args.lr})",
        flush=True,
    )
    model.train()
    optimizer.zero_grad(set_to_none=True)
    loop_t0 = time.time()
    step_loss_acc = 0.0
    log_loss_sum = 0.0
    log_steps = 0

    # Asynchronous CPU prefetching keeps A100 saturated during high-res JPEG decode & vision patchify!
    with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
        pending = [pool.submit(collator, all_mbs[i]) for i in range(min(4, len(all_mbs)))]
        next_submit = len(pending)

        for mb_idx in range(len(all_mbs)):
            cpu_batch = pending.pop(0).result()
            if next_submit < len(all_mbs):
                pending.append(pool.submit(collator, all_mbs[next_submit]))
                next_submit += 1

            batch = {k: v.to("cuda", non_blocking=True) for k, v in cpu_batch.items()}
            loss = compute_masked_loss(model, batch, autocast_dtype) / args.grad_accum
            scaler.scale(loss).backward()
            step_loss_acc += float(loss.item())

            if (mb_idx + 1) % args.grad_accum == 0:
                step = (mb_idx + 1) // args.grad_accum
                scaler.unscale_(optimizer)
                torch.nn.utils.clip_grad_norm_(all_trainable, 1.0)
                scaler.step(optimizer)
                scaler.update()
                optimizer.zero_grad(set_to_none=True)
                scheduler.step()

                log_loss_sum += step_loss_acc
                log_steps += 1
                step_loss_acc = 0.0

                if step <= 3 or step % 10 == 0 or step == total_steps:
                    elapsed = time.time() - loop_t0
                    sec_per_step = elapsed / step
                    eta_min = (total_steps - step) * sec_per_step / 60.0
                    avg_loss = log_loss_sum / max(1, log_steps)
                    lr_now = scheduler.get_last_lr()[0]
                    peak_gb = torch.cuda.max_memory_allocated() / (1024**3)
                    print(
                        f"[step {step:4d}/{total_steps}] loss={avg_loss:.4f} | lr={lr_now:.2e} | "
                        f"{sec_per_step:.2f}s/step | ETA={eta_min:.1f}m | peak={peak_gb:.1f}GB",
                        flush=True,
                    )
                    log_loss_sum = 0.0
                    log_steps = 0

                if step % 500 == 0 and step < total_steps:
                    vloss = eval_val_loss(model, collator, val_rows, max(1, args.batch_size // 2), autocast_dtype)
                    print(f"[eval step {step}] val_loss={vloss:.4f}", flush=True)
                    ckpt_step = sft_out / f"checkpoint-{step}"
                    model.save_pretrained(str(ckpt_step))

    final_dir = sft_out / "final"
    if use_lora and hasattr(model, "merge_and_unload"):
        print("[train_v2] Merging LoRA weights into base Qwen3.5-0.8B checkpoint...", flush=True)
        model = model.merge_and_unload()
    model.config.use_cache = True
    if grad_ckpt_enabled:
        model.gradient_checkpointing_disable()
    save_dtype = torch.bfloat16 if use_bf16 else torch.float16
    model = model.to(dtype=save_dtype)
    model.save_pretrained(str(final_dir), safe_serialization=True)
    processor.save_pretrained(str(final_dir))

    print("[train_v2] Running full 5-mode + 2-stage foveated + zero-shot ScreenSpot evaluation...", flush=True)
    metrics = evaluate_all_modes(
        model, processor, val_rows, fov_rows, args.data_dir, max_per_mode=160, run_screenspot=True
    )
    print("[VISION v2 METRICS]", json.dumps(metrics, indent=2), flush=True)
    (args.out_dir / "vision_metrics.json").write_text(json.dumps(metrics, indent=2))
    (args.out_dir / "BEST_MODEL_PATH.txt").write_text(str(final_dir))
    print(f"[train_v2] Finished in {(time.time()-t0)/60:.1f} min -> {final_dir}", flush=True)

    if args.hf_repo:
        try:
            from huggingface_hub import HfApi
            api = HfApi()
            api.create_repo(args.hf_repo, exist_ok=True, private=False)
            api.upload_folder(
                folder_path=str(final_dir),
                repo_id=args.hf_repo,
                commit_message="Dive-Vision-0.8B v2 (768-tok 480p + 1:1 foveated zoom + Live Eyes + unfrozen ViT)",
            )
            api.upload_file(
                path_or_fileobj=str(args.out_dir / "vision_metrics.json"),
                path_in_repo="vision_metrics.json",
                repo_id=args.hf_repo,
                commit_message="Add Dive-Vision-0.8B v2 evaluation metrics",
            )
            print(f"[train_v2] Pushed HF model -> https://huggingface.co/{args.hf_repo}", flush=True)
        except Exception as e:
            print(f"[train_v2] WARN HF model upload failed: {e}", flush=True)


if __name__ == "__main__":
    main()

"""Unified 5-mode high-res multimodal dataset builder for Dive-Vision-0.8B v2 (Qwen3.5-0.8B).

Upgrades over v1 (38.1% visual grounding @ 384px -> targeting 90%+ 2-stage visual accuracy):
  1. Mode A (dom_ril)        : UIA DOM Reflex + Mind2Web + real-trace hardening
  2. Mode B1 (vision_ril)    : High-res 480p (`max_edge=896`, ~448 vision tokens — 4.7x sharper than v1!)
                               from WaveUI + ShowUI-desktop + ShowUI-web (multi-element unpacked!) +
                               854x480 GitHub/Chess/Canvas scenes (`click!`, `annotate!`, `dbl!`, `rclick!`)
  3. Mode B2 (vision_crop)   : Stage-2 Foveated 1:1 native `448x448` lossless zoom crops carved from
                               unresized original screenshots with jittered target placement so the model
                               snaps to sub-5px accuracy without cheating at center (500,500)!
  4. Mode C (stream_ril)     : 2-frame 512x288 DXGI motion/game stream (`GOAL: "..."` exact match to Rust)
  5. Mode D (onejev)         : Byte-identical `onejev.rs::render_question` voice + visual judge (`A. yes: ...`)
  6. Mode E (live_eyes)      : Continuous zero-think 1-line scene observer (`VIEW | VISIBLE | STATE`)
                               byte-identical to `onejev.rs::build_live_eyes_prompt`!
  7. Held-out `val_foveated.jsonl` keeping original full-res screenshots for end-to-end 2-stage eval!
"""

from __future__ import annotations

import argparse
import io
import json
import random
import re
import sys
from pathlib import Path
from typing import Any

from PIL import Image, ImageDraw

SCRIPT_DIR = Path(__file__).resolve().parent
REFLEX_DIR = SCRIPT_DIR.parent / "dive_reflex"
if REFLEX_DIR.exists():
    sys.path.insert(0, str(REFLEX_DIR))

from vision_schema import (
    DOM_RIL_SYSTEM,
    LIVE_EYES_SYSTEM,
    ONEJEV_SYSTEM,
    STREAM_RIL_SYSTEM,
    VISION_RIL_SYSTEM,
)


def save_resized_jpeg(
    img: Image.Image,
    out_path: Path,
    max_edge: int = 896,
    quality: int = 90,
) -> tuple[int, int]:
    if img.mode != "RGB":
        img = img.convert("RGB")
    w, h = img.size
    if max(w, h) > max_edge:
        scale = max_edge / float(max(w, h))
        # Snap to multiples of 32 (exact Qwen3.5 16x2 vision patch-merge grid)
        nw = max(32, int(round(w * scale / 32.0) * 32))
        nh = max(32, int(round(h * scale / 32.0) * 32))
        img = img.resize((nw, nh), Image.Resampling.BICUBIC)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    img.save(out_path, format="JPEG", quality=quality)
    return img.size


def clamp_1000(v: float) -> int:
    return max(0, min(1000, int(round(v))))


def extract_foveated_1to1_crop(
    orig_pil: Image.Image,
    bbox_norm: list[int],
    rng: random.Random,
    crop_side: int = 448,
) -> tuple[Image.Image, list[int], int, int] | None:
    """Carves a jittered 1:1 native-pixel `crop_side x crop_side` tile around `bbox_norm`
    directly from the unresized high-res screenshot (matching `executor.rs::compute_foveated_crop`).
    Returns `(crop_pil, crop_bbox_norm, cx_norm, cy_norm)` or `None` if image is too small.
    """
    ow, oh = orig_pil.size
    if max(ow, oh) < 560 or ow < 224 or oh < 224:
        return None
    x1 = bbox_norm[0] / 1000.0 * ow
    y1 = bbox_norm[1] / 1000.0 * oh
    x2 = bbox_norm[2] / 1000.0 * ow
    y2 = bbox_norm[3] / 1000.0 * oh
    bw, bh = max(2.0, x2 - x1), max(2.0, y2 - y1)
    cw = min(crop_side, ow)
    ch = min(crop_side, oh)
    # Skip huge containers that already fill >82% of the crop
    if bw > cw * 0.82 or bh > ch * 0.82:
        return None

    tcx = (x1 + x2) * 0.5
    tcy = (y1 + y2) * 0.5

    # Random jitter keeps target anywhere inside [15%..85%] of the crop (prevents center bias!)
    max_jx = max(24.0, cw * 0.34)
    max_jy = max(24.0, ch * 0.34)
    jx = rng.uniform(-max_jx, max_jx)
    jy = rng.uniform(-max_jy, max_jy)

    cl = int(round(tcx + jx - cw * 0.5))
    ct = int(round(tcy + jy - ch * 0.5))
    cl = max(0, min(ow - cw, cl))
    ct = max(0, min(oh - ch, ct))

    # Verify target center is comfortably inside [8%..92%] of the tile
    rel_cx = (tcx - cl) / float(cw)
    rel_cy = (tcy - ct) / float(ch)
    if not (0.08 <= rel_cx <= 0.92 and 0.08 <= rel_cy <= 0.92):
        cl = max(0, min(ow - cw, int(round(tcx - cw * 0.5))))
        ct = max(0, min(oh - ch, int(round(tcy - ch * 0.5))))

    crop_pil = orig_pil.crop((cl, ct, cl + cw, ct + ch))
    nx1 = clamp_1000((max(cl, x1) - cl) / float(cw) * 1000.0)
    ny1 = clamp_1000((max(ct, y1) - ct) / float(ch) * 1000.0)
    nx2 = clamp_1000((min(cl + cw, x2) - cl) / float(cw) * 1000.0)
    ny2 = clamp_1000((min(ct + ch, y2) - ct) / float(ch) * 1000.0)
    if nx2 <= nx1:
        nx2 = min(1000, nx1 + 8)
    if ny2 <= ny1:
        ny2 = min(1000, ny1 + 8)
    cx = clamp_1000((tcx - cl) / float(cw) * 1000.0)
    cy = clamp_1000((tcy - ct) / float(ch) * 1000.0)
    return crop_pil, [nx1, ny1, nx2, ny2], cx, cy


def make_ril_row(
    mode: str,
    category: str,
    system: str,
    user_text: str,
    ril_target: str,
    images: list[str] | None = None,
    bbox_norm: list[int] | None = None,
) -> dict[str, Any]:
    assert ril_target.startswith("«") and ril_target.endswith("»"), ril_target
    row: dict[str, Any] = {
        "mode": mode,
        "category": category,
        "system": system,
        "user": user_text,
        "target": ril_target,
        "images": images or [],
    }
    if bbox_norm is not None:
        row["bbox_norm"] = bbox_norm
    return row


def make_onejev_row(
    category: str,
    state_obj: dict[str, Any],
    instructions: str,
    options: list[tuple[str, str, str]],
    gold_letter: str,
    images: list[str] | None = None,
) -> dict[str, Any]:
    """Formats BYTE-IDENTICAL `crates/buadive-providers/src/onejev.rs::render_question` prompt!
    Each option is `(letter, label, desc)` -> `A. yes: ...` + `Answer with one letter: A, B.`
    """
    state_json = json.dumps(state_obj, indent=2, ensure_ascii=False)
    opt_lines = [
        f"{letter}. {label}: {desc}" if desc else f"{letter}. {label}"
        for letter, label, desc in options
    ]
    letters_csv = ", ".join(letter for letter, _, _ in options)
    user_text = (
        f"<state>\n{state_json}\n</state>\n\n"
        f"Question: {instructions}\n\n"
        f"Options:\n" + "\n".join(opt_lines) + "\n\n"
        f"Answer with one letter: {letters_csv}."
    )
    return {
        "mode": "onejev",
        "category": category,
        "system": ONEJEV_SYSTEM,
        "user": user_text,
        "target": gold_letter,
        "images": images or [],
    }


def make_live_eyes_row(
    category: str,
    win_title: str,
    goal_hint: str,
    view: str,
    visible: str,
    state: str,
    img_rel: str,
) -> dict[str, Any]:
    """Formats BYTE-IDENTICAL `crates/buadive-providers/src/onejev.rs::build_live_eyes_prompt`!"""
    assert state in ("ready", "loading", "popup", "blocked"), state
    short_win = " ".join(win_title.split())[:64]
    short_goal = " ".join(goal_hint.split())[:80]
    short_view = " ".join(view.split())[:68]
    short_vis = " ".join(visible.split())[:130]
    target = f"VIEW: {short_view} | VISIBLE: {short_vis} | STATE: {state}"
    return {
        "mode": "live_eyes",
        "category": category,
        "system": LIVE_EYES_SYSTEM,
        "user": f'<image>\nWIN: "{short_win}"\nGOAL: "{short_goal}"',
        "target": target,
        "images": [img_rel],
    }


# ---------------------------------------------------------------------------
# Mode A: UIA DOM Reflex + Real-Trace Hardening
# ---------------------------------------------------------------------------

def build_real_trace_hardening_rows(rng: random.Random, n: int = 1600) -> list[dict[str, Any]]:
    rows: list[dict[str, Any]] = []
    repos = ["BUADive", "OpenBUA", "LocalJarvis", "FlashCUA", "SkydiveRS", "RuneUI"]
    owners = ["AliSharjeell", "vercel", "ggml-org", "openai", "anthropics"]
    channels = ["MrBeast", "MKBHD", "Fireship", "Veritasium", "3Blue1Brown", "LinusTechTips"]
    apps = ["Docs", "Notepad", "WhatsApp", "Slack", "Notion"]

    for i in range(n):
        kind = i % 5
        if kind == 0:
            owner, repo = rng.choice(owners), rng.choice(repos)
            stars = rng.randint(12, 94000)
            eid = f"e{rng.randint(10, 68)}"
            state_lbl = rng.choice([f"Unstar {owner}/{repo}", f"Starred ({stars})", f"Star {owner}/{repo}"])
            speech = rng.choice([
                "highlight how many stars it has",
                "Yeah, highlight how many stars it has.",
                "I told you to highlight and not click.",
                "show me where the star count is without clicking",
                "point out the stars button don't click it",
            ])
            dom = (
                f'SPEECH[final]: "{speech}"\n'
                f'WIN: "Main: {owner}/{repo}" (Dia.exe) [0,0..1920,1080]\n'
                f'TABS: ["*ACTIVE* {owner}/{repo}"]\n'
                f'UI (4 nodes, 4 interactive, 12ms):\n'
                f'e12 link "Code" @(120,180) [inv]\n'
                f'e24 link "Issues" @(220,180) [inv]\n'
                f'{eid} btn "{state_lbl}" @(1420,210) [inv]\n'
                f'e70 btn "Code" @(1540,290) [exp]'
            )
            rows.append(make_ril_row("dom_ril", "hard_highlight_no_click", DOM_RIL_SYSTEM, dom, f"«annotate!{eid}»"))

        elif kind == 1:
            ch, dest = rng.choice(channels), rng.choice(apps)
            speech = rng.choice([
                f"Search {ch} and go to his most popular video then copy the link and paste it in {dest}",
                f"just copy the link of {ch}'s most popular video and paste it in {dest}",
                f"find {ch} latest video copy url and send it in {dest}",
                f"Open {dest} and write a summary of {ch}'s channel",
            ])
            dom = (
                f'SPEECH[final]: "{speech}"\n'
                f'WIN: "Main: (2) YouTube" (Dia.exe) [0,0..1920,1080]\n'
                f'TABS: ["*ACTIVE* (2) YouTube", "Untitled document"]\n'
                f'UI (4 nodes, 4 interactive, 14ms):\n'
                f'e7 edit "Search" @(800,90) [val]\n'
                f'e10 btn "Copy link" @(1580,55) [inv]\n'
                f'e21 link "Home" @(80,220) [inv]\n'
                f'e22 link "Shorts" @(80,270) [inv]'
            )
            rows.append(
                make_ril_row("dom_ril", "hard_multistep_escalate", DOM_RIL_SYSTEM, dom, '«escalate!plan,"multi_step"»')
            )

        elif kind == 2:
            speech = rng.choice([
                "Bro, it's literally there.",
                "No bro star it back",
                "Why did you paste youtube.com?",
                "Wait what are you doing?",
                "Bro fast I want to win",
            ])
            dom = (
                f'SPEECH[final]: "{speech}"\n'
                f'WIN: "Main: Google Chrome" (chrome.exe) [0,0..1920,1080]\n'
                f'UI (3 nodes, 3 interactive, 10ms):\n'
                f'e3 btn "Back" @(40,55) [inv]\n'
                f'e6 btn "Reload" @(95,55) [inv]\n'
                f'e10 btn "Copy link" @(1550,55) [inv]'
            )
            rows.append(
                make_ril_row("dom_ril", "hard_conversational_escalate", DOM_RIL_SYSTEM, dom, '«escalate!plan,"clarify"»')
            )

        elif kind == 3:
            game = rng.choice(["Tetris", "2048", "Chess.com", "MS Paint", "Excalidraw", "Figma"])
            speech = rng.choice([
                f"play {game}",
                f"draw a house in {game}",
                f"highlight the score in {game}",
                "move the falling block left",
            ])
            dom = (
                f'SPEECH[final]: "{speech}"\n'
                f'WIN: "Main: {game}" (Dia.exe) [0,0..1920,1080]\n'
                f'UI (2 nodes, 0 interactive, 8ms):\n'
                f'e30 doc "" @(960,540)\n'
                f'e31 img "" @(960,540)'
            )
            rows.append(
                make_ril_row("dom_ril", "hard_canvas_vision", DOM_RIL_SYSTEM, dom, '«escalate!vision,"canvas_no_dom"»')
            )

        else:
            speech, key = rng.choice([
                ("move left", "left"),
                ("go right", "right"),
                ("rotate up", "up"),
                ("drop down", "down"),
                ("hard drop", "space"),
                ("press escape", "escape"),
                ("press enter", "enter"),
                ("undo", "ctrl+z"),
                ("copy that", "ctrl+c"),
                ("paste it", "ctrl+v"),
            ])
            dom = (
                f'SPEECH[final]: "{speech}"\n'
                f'WIN: "Main: Game" (Dia.exe) [0,0..1920,1080]\n'
                f'UI (2 nodes, 2 interactive, 9ms):\n'
                f'e4 btn "Reload" @(95,55) [inv]\n'
                f'e12 doc "Game" @(960,540)'
            )
            rows.append(make_ril_row("dom_ril", "hard_clean_hotkey", DOM_RIL_SYSTEM, dom, f"«key!{key}»"))
    return rows


def build_dom_ril_rows(rng: random.Random, n_synth: int = 7500, n_mind2web: int = 3500) -> tuple[list[dict], list[dict]]:
    rows: list[dict] = []
    import build_dataset as reflex_ds  # type: ignore

    weighted_gens = [
        (reflex_ds.gen_open_or_switch, 15),
        (reflex_ds.gen_url_fastpath, 10),
        (reflex_ds.gen_open_app, 8),
        (reflex_ds.gen_dom_click_or_toggle, 20),
        (reflex_ds.gen_overlay_priority, 10),
        (reflex_ds.gen_type_and_search, 14),
        (reflex_ds.gen_whatsapp_contact, 6),
        (reflex_ds.gen_scroll_or_hotkey, 11),
        (reflex_ds.gen_sandbox_batch, 4),
        (reflex_ds.gen_consequential_confirm, 10),
        (reflex_ds.gen_wait_speech_or_noop_or_stop, 13),
        (reflex_ds.gen_mid_sentence_correction, 6),
        (reflex_ds.gen_app_control, 4),
        (reflex_ds.gen_find_or_escalate, 14),
    ]
    gens = [g for g, _ in weighted_gens]
    weights = [w for _, w in weighted_gens]

    print(f"[build_v2] Generating {n_synth} Dive-Reflex synthetic DOM rows...", flush=True)
    for _ in range(n_synth):
        r = rng.choices(gens, weights=weights, k=1)[0](rng)
        rows.append(
            make_ril_row(
                "dom_ril",
                f"dom_{r['category']}",
                DOM_RIL_SYSTEM,
                r["messages"][1]["content"],
                r["messages"][2]["content"],
            )
        )

    if n_mind2web > 0:
        print(f"[build_v2] Loading up to {n_mind2web} real Multimodal-Mind2Web DOM rows...", flush=True)
        hf_rows = reflex_ds.load_hf_mind2web_samples(n_mind2web, 42)
        for r in hf_rows:
            rows.append(
                make_ril_row(
                    "dom_ril",
                    "dom_hf_mind2web",
                    DOM_RIL_SYSTEM,
                    r["messages"][1]["content"],
                    r["messages"][2]["content"],
                )
            )

    rows.extend(build_real_trace_hardening_rows(rng, n=1600))
    rng.shuffle(rows)
    n_val = min(400, max(100, len(rows) // 25))
    return rows[n_val:], rows[:n_val]


# ---------------------------------------------------------------------------
# Mode B1 (480p 768-tok) + Mode B2 (1:1 Native 448x448 Zoom) + Mode E Pool
# ---------------------------------------------------------------------------

def decode_pil_image(obj: Any) -> Image.Image | None:
    if obj is None:
        return None
    if isinstance(obj, Image.Image):
        return obj
    if isinstance(obj, dict) and obj.get("bytes"):
        return Image.open(io.BytesIO(obj["bytes"]))
    if isinstance(obj, (bytes, bytearray)):
        return Image.open(io.BytesIO(obj))
    return None


def norm_bbox_any(bbox: list[Any], w: float, h: float) -> list[int] | None:
    if not bbox or len(bbox) != 4:
        return None
    try:
        vals = [float(c) for c in bbox]
    except (TypeError, ValueError):
        return None
    if max(vals) <= 1.05:
        nx1, ny1, nx2, ny2 = [clamp_1000(c * 1000.0) for c in vals]
    else:
        nx1, ny1 = clamp_1000(vals[0] / max(1.0, w) * 1000.0), clamp_1000(vals[1] / max(1.0, h) * 1000.0)
        nx2, ny2 = clamp_1000(vals[2] / max(1.0, w) * 1000.0), clamp_1000(vals[3] / max(1.0, h) * 1000.0)
    if nx2 <= nx1 or ny2 <= ny1:
        return None
    return [nx1, ny1, nx2, ny2]


def clean_domain_from_url(url_hint: str) -> str:
    s = str(url_hint or "").strip()
    m = re.search(r"((?:www\.)?[a-zA-Z0-9-]+\.(?:com|org|net|io|ai|gov|edu|co|dev|app))", s)
    if m:
        return m.group(1).removeprefix("www.")
    parts = [p for p in re.split(r"[/\\_-]+", s) if p and not p.isdigit() and p.lower() not in ("screenshots", "screen", "screenshot", "png", "jpg")]
    return " ".join(parts[:2]) if parts else "web page"


def make_grounding_prompt_and_target(
    rng: random.Random,
    inst: str,
    cx: int,
    cy: int,
    idx_salt: int,
    force_click: bool = False,
) -> tuple[str, str, str]:
    """Returns (user_prompt, ril_target, sub_tag)."""
    mod = idx_salt % 20
    if not force_click and mod in (0, 1, 2):
        # 15% highlight/annotate -> MUST emit annotate!x,y, NEVER click!
        prompt = rng.choice([
            f'SPEECH[final]: "highlight {inst}"',
            f'SPEECH[final]: "show me where {inst} is without clicking"',
            f'SPEECH[final]: "point to {inst}"',
            f'SPEECH[final]: "highlight {inst} on screen"',
        ])
        return prompt, f"«annotate!{cx},{cy}»", "highlight"
    if not force_click and mod == 3:
        prompt = rng.choice([
            f'SPEECH[final]: "right click {inst}"',
            f'SPEECH[final]: "open context menu on {inst}"',
        ])
        return prompt, f"«rclick!{cx},{cy}»", "rclick"
    if not force_click and mod == 4:
        prompt = f'SPEECH[final]: "double click {inst}"'
        return prompt, f"«dbl!{cx},{cy}»", "dbl"
    prompt = rng.choice([
        f'SPEECH[final]: "click {inst}"',
        f'SPEECH[final]: "click {inst}"',
        f'SPEECH[final]: "{inst}"',
        f'SPEECH[final]: "press {inst}"',
        f'SPEECH[final]: "select {inst}"',
    ])
    return prompt, f"«click!{cx},{cy}»", "click"


def load_real_gui_grounding_v2(
    rng: random.Random,
    img_dir: Path,
    n_waveui: int = 12000,
    n_showui_desktop: int = 6500,
    n_showui_web_pages: int = 2500,
    max_edge: int = 896,
) -> tuple[list[dict], list[dict], list[dict], list[dict], list[dict], list[tuple[str, str, str]]]:
    """Builds high-res 480p grounding + 1:1 448x448 zoom crops + real-screenshot Live Eyes rows
    + full-res held-out 2-stage foveated validation set!
    Returns `(vis_train, vis_val, eyes_train, eyes_val, foveated_val, bg_pool)`.
    """
    vis_train: list[dict] = []
    vis_val: list[dict] = []
    eyes_train: list[dict] = []
    eyes_val: list[dict] = []
    foveated_val: list[dict] = []
    bg_pool: list[tuple[str, str, str]] = []  # (rel_img, win_label, visible_desc)

    if n_waveui <= 0 and n_showui_desktop <= 0 and n_showui_web_pages <= 0:
        return vis_train, vis_val, eyes_train, eyes_val, foveated_val, bg_pool

    from datasets import load_dataset
    img_idx = 0
    crop_idx = 0
    fov_idx = 0

    def add_grounding_and_crop(
        orig_pil: Image.Image,
        saved_full_rel: str,
        inst: str,
        bbox_norm: list[int],
        source_cat: str,
        is_val: bool,
        add_crop: bool = True,
        save_fov_orig: bool = False,
    ) -> None:
        nonlocal crop_idx, fov_idx
        inst_clean = " ".join(str(inst or "").split()).strip()
        if not inst_clean or len(inst_clean) > 150:
            return
        cx = (bbox_norm[0] + bbox_norm[2]) // 2
        cy = (bbox_norm[1] + bbox_norm[3]) // 2
        prompt_line, target, sub_tag = make_grounding_prompt_and_target(
            rng, inst_clean, cx, cy, crop_idx + len(vis_train) + len(vis_val)
        )
        full_row = make_ril_row(
            "vision_ril",
            f"{source_cat}_{sub_tag}",
            VISION_RIL_SYSTEM,
            f"<image>\n{prompt_line}",
            target,
            images=[saved_full_rel],
            bbox_norm=bbox_norm,
        )
        (vis_val if is_val else vis_train).append(full_row)

        # Save true full-res original for end-to-end 2-stage foveated validation!
        if save_fov_orig and is_val and fov_idx < 200 and max(orig_pil.size) >= 640 and sub_tag == "click":
            fov_idx += 1
            orig_rel = f"imgs_orig/fov_{source_cat}_{fov_idx:04d}.jpg"
            save_resized_jpeg(orig_pil, img_dir / orig_rel, max_edge=1920, quality=92)
            foveated_val.append({
                "source": source_cat,
                "instruction": inst_clean,
                "full_img": saved_full_rel,
                "orig_img": orig_rel,
                "bbox_norm": bbox_norm,
                "target": f"«click!{cx},{cy}»",
            })

        # Stage-2 Foveated 1:1 native 448x448 zoom crop from UNRESIZED original screenshot!
        if add_crop:
            res = extract_foveated_1to1_crop(orig_pil, bbox_norm, rng, crop_side=448)
            if res is not None:
                crop_pil, c_bbox, ccx, ccy = res
                crop_idx += 1
                crop_rel = f"imgs_crop/{source_cat}_c{crop_idx:06d}.jpg"
                crop_path = img_dir / crop_rel
                crop_path.parent.mkdir(parents=True, exist_ok=True)
                crop_pil.convert("RGB").save(crop_path, format="JPEG", quality=92)
                c_prompt, c_target, c_sub = make_grounding_prompt_and_target(
                    rng, inst_clean, ccx, ccy, crop_idx, force_click=(sub_tag == "click" and crop_idx % 6 != 0)
                )
                crop_row = make_ril_row(
                    "vision_ril_crop",
                    f"{source_cat}_crop_{c_sub}",
                    VISION_RIL_SYSTEM,
                    f"<image>\n{c_prompt}",
                    c_target,
                    images=[crop_rel],
                    bbox_norm=c_bbox,
                )
                (vis_val if is_val else vis_train).append(crop_row)

    # 1. agentsea/wave-ui (high-res desktop + web + mobile with rich metadata for Live Eyes!)
    if n_waveui > 0:
        print(f"[build_v2] Streaming agentsea/wave-ui (target {n_waveui} train + 320 val @ {max_edge}px + 1:1 crops)...", flush=True)
        for split, limit, is_val in [("train", n_waveui, False), ("validation", 320, True)]:
            try:
                ds = load_dataset("agentsea/wave-ui", split=split, streaming=True)
                count = 0
                for item in ds:
                    if count >= limit:
                        break
                    pil = decode_pil_image(item.get("image"))
                    if pil is None:
                        continue
                    res = item.get("resolution")
                    w = float(res[0]) if res and len(res) >= 2 and res[0] else float(pil.size[0])
                    h = float(res[1]) if res and len(res) >= 2 and res[1] else float(pil.size[1])
                    bbox_norm = norm_bbox_any(item.get("bbox"), w, h)
                    if bbox_norm is None:
                        continue
                    inst = item.get("instruction") or item.get("name") or item.get("description") or ""
                    inst = " ".join(str(inst).split()).strip()
                    if not inst or len(inst) > 150:
                        continue

                    img_idx += 1
                    rel = f"imgs/waveui_{img_idx:06d}.jpg"
                    save_resized_jpeg(pil, img_dir / rel, max_edge=max_edge, quality=90)

                    plat = str(item.get("platform") or "desktop").strip()
                    src = str(item.get("source") or "app").strip()
                    name_lbl = str(item.get("name") or inst).strip()
                    desc_lbl = str(item.get("description") or "").strip()
                    ocr_lbl = str(item.get("OCR") or "").strip()
                    if ocr_lbl.lower() == "none":
                        ocr_lbl = ""
                    vis_bits = [b for b in [name_lbl, ocr_lbl[:40] if ocr_lbl else "", desc_lbl[:60] if desc_lbl else ""] if b]
                    vis_text = ", ".join(dict.fromkeys(vis_bits))[:125] or inst
                    view_text = f"{plat.title()} app ({src})"

                    if len(bg_pool) < 2400 and not is_val:
                        bg_pool.append((rel, view_text, vis_text))

                    add_grounding_and_crop(
                        pil, rel, inst, bbox_norm, "waveui", is_val,
                        add_crop=(count % 2 == 0 or is_val),
                        save_fov_orig=(is_val and count < 120),
                    )

                    # Also emit a real-screenshot Mode E `[LIVE EYES]` row on 15% of WaveUI screens!
                    if (count % 7 == 0 and len(eyes_train) < 2200) or (is_val and count < 60):
                        eye_row = make_live_eyes_row(
                            "eyes_waveui_ready",
                            view_text,
                            inst,
                            view_text,
                            vis_text,
                            "ready",
                            rel,
                        )
                        (eyes_val if is_val else eyes_train).append(eye_row)

                    count += 1
                    if count % 2500 == 0:
                        print(f"  [wave-ui {split}] {count}/{limit} (crops={crop_idx})", flush=True)
            except Exception as e:
                print(f"[build_v2] WARN wave-ui {split} failed: {e}", flush=True)

    # 2. showlab/ShowUI-desktop (crisp high-res Windows/macOS desktop apps!)
    if n_showui_desktop > 0:
        print(f"[build_v2] Streaming showlab/ShowUI-desktop (target {n_showui_desktop} + 200 val @ {max_edge}px + 1:1 crops)...", flush=True)
        try:
            ds = load_dataset("showlab/ShowUI-desktop", split="train", streaming=True)
            count = 0
            for item in ds:
                if count >= n_showui_desktop + 200:
                    break
                pil = decode_pil_image(item.get("image"))
                if pil is None:
                    continue
                w, h = float(pil.size[0]), float(pil.size[1])
                bbox_norm = norm_bbox_any(item.get("bbox"), w, h)
                if bbox_norm is None:
                    pt = item.get("point")
                    if pt and len(pt) == 2:
                        px, py = float(pt[0]), float(pt[1])
                        cx = clamp_1000(px * 1000.0 if max(px, py) <= 1.05 else px / max(1.0, w) * 1000.0)
                        cy = clamp_1000(py * 1000.0 if max(px, py) <= 1.05 else py / max(1.0, h) * 1000.0)
                        bbox_norm = [max(0, cx - 28), max(0, cy - 18), min(1000, cx + 28), min(1000, cy + 18)]
                    else:
                        continue
                inst = " ".join(str(item.get("instruction") or "").split()).strip()
                if not inst or len(inst) > 150:
                    continue
                is_val = count >= n_showui_desktop
                img_idx += 1
                rel = f"imgs/sdesk_{img_idx:06d}.jpg"
                save_resized_jpeg(pil, img_dir / rel, max_edge=max_edge, quality=90)
                app_hint = clean_domain_from_url(item.get("image_url") or "desktop app")
                if len(bg_pool) < 3200 and not is_val:
                    bg_pool.append((rel, app_hint, inst))
                add_grounding_and_crop(
                    pil, rel, inst, bbox_norm, "showui_desk", is_val,
                    add_crop=(count % 2 == 0 or is_val),
                    save_fov_orig=(is_val and (count - n_showui_desktop) < 80),
                )
                count += 1
                if count % 1500 == 0:
                    print(f"  [showui_desk] {count}/{n_showui_desktop} (crops={crop_idx})", flush=True)
        except Exception as e:
            print(f"[build_v2] WARN showlab/ShowUI-desktop failed: {e}", flush=True)

    # 3. showlab/ShowUI-web (MULTI-ELEMENT UNPACKED! High-res web grounding + 1:1 crops + real Live Eyes!)
    if n_showui_web_pages > 0:
        print(f"[build_v2] Streaming showlab/ShowUI-web ({n_showui_web_pages} multi-element pages @ {max_edge}px)...", flush=True)
        try:
            ds = load_dataset("showlab/ShowUI-web", split="train", streaming=True)
            pages = 0
            for item in ds:
                if pages >= n_showui_web_pages + 90:
                    break
                pil = decode_pil_image(item.get("image"))
                if pil is None:
                    continue
                w, h = float(pil.size[0]), float(pil.size[1])
                raw_insts = item.get("instruction")
                raw_bboxes = item.get("bbox")
                raw_types = item.get("type")
                if isinstance(raw_insts, list) and isinstance(raw_bboxes, list):
                    elems: list[tuple[str, list[int], str]] = []
                    for idx_e, (ei, eb) in enumerate(zip(raw_insts, raw_bboxes)):
                        s_i = " ".join(str(ei or "").split()).strip()
                        bn = norm_bbox_any(eb, w, h)
                        et = str(raw_types[idx_e]) if isinstance(raw_types, list) and idx_e < len(raw_types) else ""
                        if s_i and len(s_i) <= 120 and bn is not None:
                            elems.append((s_i, bn, et))
                else:
                    s_i = " ".join(str(raw_insts or "").split()).strip()
                    bn = norm_bbox_any(raw_bboxes, w, h)
                    elems = [(s_i, bn, str(raw_types or ""))] if s_i and bn is not None else []
                if not elems:
                    continue

                is_val = pages >= n_showui_web_pages
                img_idx += 1
                rel = f"imgs/sweb_{img_idx:06d}.jpg"
                save_resized_jpeg(pil, img_dir / rel, max_edge=max_edge, quality=90)

                domain = clean_domain_from_url(item.get("image_url") or "")
                # Distinct visible labels for ground-truth `[LIVE EYES]` scene caption!
                uniq_labels: list[str] = []
                for lbl, _, _ in elems:
                    short = lbl[:32]
                    if short.lower() not in {u.lower() for u in uniq_labels}:
                        uniq_labels.append(short)
                    if len(uniq_labels) >= 6:
                        break
                vis_summary = ", ".join(uniq_labels)
                view_label = f"{domain} web page"
                if len(bg_pool) < 4200 and not is_val:
                    bg_pool.append((rel, view_label, vis_summary))

                # Unpack up to 4 diverse elements per page (reusing the same full JPEG -> super fast!)
                picked = rng.sample(elems, k=min(4 if not is_val else 2, len(elems)))
                for e_idx, (e_inst, e_bbox, _) in enumerate(picked):
                    add_grounding_and_crop(
                        pil, rel, e_inst, e_bbox, "showui_web", is_val,
                        add_crop=(e_idx < 2),
                        save_fov_orig=(is_val and e_idx == 0),
                    )

                # Rich multi-element real-screenshot Mode E `[LIVE EYES]` row!
                if len(eyes_train) < 4500 or is_val:
                    sample_goal = rng.choice([picked[0][0], f"browse {domain}", ""])
                    eye_row = make_live_eyes_row(
                        "eyes_showui_web_ready",
                        view_label,
                        sample_goal,
                        view_label,
                        vis_summary,
                        "ready",
                        rel,
                    )
                    (eyes_val if is_val else eyes_train).append(eye_row)

                pages += 1
                if pages % 500 == 0:
                    print(f"  [showui_web] {pages}/{n_showui_web_pages} pages (vis_train={len(vis_train)}, crops={crop_idx}, eyes={len(eyes_train)})", flush=True)
        except Exception as e:
            print(f"[build_v2] WARN showlab/ShowUI-web failed: {e}", flush=True)

    return vis_train, vis_val, eyes_train, eyes_val, foveated_val, bg_pool


def load_os_atlas_desktop(
    rng: random.Random,
    img_dir: Path,
    n_screens: int = 2400,
    max_edge: int = 896,
) -> tuple[list[dict], list[dict], list[dict], list[dict], list[dict], list[tuple[str, str, str]]]:
    """Loads real high-res macOS + Linux desktop screens from `OS-Copilot/OS-Atlas-data`
    directly from zip archives in memory (no disk extraction waste!) to generate:
      - High-res 896px full-screen desktop grounding (up to 5 elements/screen)
      - Lossless 1:1 native 448x448 foveated zoom crops (up to 2 crops/screen)
      - Multi-element real desktop `[LIVE EYES]` captions
      - Held-out full-res 2-stage foveated val samples!
    """
    vis_tr, vis_va = [], []
    eye_tr, eye_va = [], []
    fov_va: list[dict] = []
    bg_pool: list[tuple[str, str, str]] = []
    if n_screens <= 0:
        return vis_tr, vis_va, eye_tr, eye_va, fov_va, bg_pool

    import zipfile
    from huggingface_hub import hf_hub_download

    per_os = max(1, n_screens // 2)
    img_idx = 0
    crop_idx = 0
    fov_idx = 0

    for os_name, json_file, zip_file in [
        ("linux", "desktop_domain/linux_splited.json", "desktop_domain/linux_images.zip"),
        ("macos", "desktop_domain/macos_splited.json", "desktop_domain/macos_images.zip"),
    ]:
        print(f"[build_v2] Downloading OS-Atlas {os_name} desktop metadata + zip...", flush=True)
        try:
            meta_p = Path(hf_hub_download("OS-Copilot/OS-Atlas-data", json_file, repo_type="dataset"))
            zip_p = Path(hf_hub_download("OS-Copilot/OS-Atlas-data", zip_file, repo_type="dataset"))
            records = json.loads(meta_p.read_text(encoding="utf-8"))
            rng.shuffle(records)
            with zipfile.ZipFile(zip_p, "r") as zf:
                name_map = {Path(m).name: m for m in zf.namelist() if not m.endswith("/")}
                used = 0
                for rec in records:
                    if used >= per_os + 60:
                        break
                    fname = Path(str(rec.get("img_filename") or "")).name
                    member = name_map.get(fname)
                    if not member:
                        continue
                    raw_elems = rec.get("elements") or []
                    clean_elems: list[tuple[str, list[int]]] = []
                    for el in raw_elems:
                        inst = " ".join(str(el.get("instruction") or "").split()).strip()
                        bb = el.get("bbox")
                        if not inst or len(inst) > 110 or not bb or len(bb) != 4:
                            continue
                        try:
                            vals = [float(v) for v in bb]
                        except (TypeError, ValueError):
                            continue
                        if min(vals) < -0.02 or max(vals) > 1.05:
                            continue
                        bn = [clamp_1000(v * 1000.0) for v in vals]
                        if bn[2] <= bn[0] + 4 or bn[3] <= bn[1] + 4:
                            continue
                        clean_elems.append((inst, bn))
                    if not clean_elems:
                        continue

                    try:
                        with zf.open(member) as mf:
                            orig_pil = Image.open(io.BytesIO(mf.read())).convert("RGB")
                    except Exception:
                        continue

                    is_val = used >= per_os
                    img_idx += 1
                    rel = f"imgs/osatlas_{os_name}_{img_idx:05d}.jpg"
                    save_resized_jpeg(orig_pil, img_dir / rel, max_edge=max_edge, quality=90)

                    uniq_lbls: list[str] = []
                    for lbl, _ in clean_elems:
                        short = lbl[:32]
                        if short.lower() not in {u.lower() for u in uniq_lbls}:
                            uniq_lbls.append(short)
                        if len(uniq_lbls) >= 6:
                            break
                    view_lbl = f"{os_name.title()} desktop window"
                    vis_lbl = ", ".join(uniq_lbls)
                    if len(bg_pool) < 1200 and not is_val:
                        bg_pool.append((rel, view_lbl, vis_lbl))

                    picked = rng.sample(clean_elems, k=min(5 if not is_val else 2, len(clean_elems)))
                    for e_idx, (e_inst, e_bb) in enumerate(picked):
                        cx = (e_bb[0] + e_bb[2]) // 2
                        cy = (e_bb[1] + e_bb[3]) // 2
                        prompt_line, target, sub_tag = make_grounding_prompt_and_target(
                            rng, e_inst, cx, cy, img_idx * 7 + e_idx
                        )
                        row = make_ril_row(
                            "vision_ril", f"osatlas_{os_name}_{sub_tag}", VISION_RIL_SYSTEM,
                            f"<image>\n{prompt_line}", target, images=[rel], bbox_norm=e_bb,
                        )
                        (vis_va if is_val else vis_tr).append(row)

                        if is_val and e_idx == 0 and fov_idx < 80 and sub_tag == "click":
                            fov_idx += 1
                            orig_rel = f"imgs_orig/fov_osatlas_{os_name}_{fov_idx:04d}.jpg"
                            save_resized_jpeg(orig_pil, img_dir / orig_rel, max_edge=1920, quality=92)
                            fov_va.append({
                                "source": f"osatlas_{os_name}",
                                "instruction": e_inst,
                                "full_img": rel,
                                "orig_img": orig_rel,
                                "bbox_norm": e_bb,
                                "target": f"«click!{cx},{cy}»",
                            })

                        if e_idx < 2:
                            res = extract_foveated_1to1_crop(orig_pil, e_bb, rng, crop_side=448)
                            if res is not None:
                                c_pil, c_bb, ccx, ccy = res
                                crop_idx += 1
                                c_rel = f"imgs_crop/osatlas_{os_name}_c{crop_idx:06d}.jpg"
                                c_path = img_dir / c_rel
                                c_path.parent.mkdir(parents=True, exist_ok=True)
                                c_pil.convert("RGB").save(c_path, format="JPEG", quality=92)
                                cp, ct, cs = make_grounding_prompt_and_target(
                                    rng, e_inst, ccx, ccy, crop_idx, force_click=(sub_tag == "click" and crop_idx % 6 != 0)
                                )
                                c_row = make_ril_row(
                                    "vision_ril_crop", f"osatlas_{os_name}_crop_{cs}", VISION_RIL_SYSTEM,
                                    f"<image>\n{cp}", ct, images=[c_rel], bbox_norm=c_bb,
                                )
                                (vis_va if is_val else vis_tr).append(c_row)

                    if used % 2 == 0 or is_val:
                        er = make_live_eyes_row(
                            f"eyes_osatlas_{os_name}", view_lbl, picked[0][0], view_lbl, vis_lbl, "ready", rel
                        )
                        (eye_va if is_val else eye_tr).append(er)

                    used += 1
                    if used % 400 == 0:
                        print(f"  [os-atlas {os_name}] {used}/{per_os} screens (vis={len(vis_tr)}, crops={crop_idx})", flush=True)
        except Exception as e:
            print(f"[build_v2] WARN OS-Atlas {os_name} failed: {e}", flush=True)

    return vis_tr, vis_va, eye_tr, eye_va, fov_va, bg_pool


# ---------------------------------------------------------------------------
# Mode C (512x288 2-Frame Stream) + High-Res 854x480 GitHub / Chess / Canvas
# ---------------------------------------------------------------------------

def render_tetris_pair(rng: random.Random) -> tuple[Image.Image, Image.Image, str, str]:
    w, h = 512, 288
    cols, rows_n = 10, 14
    cell = 17
    ox = (w - cols * cell) // 2
    oy = 22
    gap_col = rng.randint(1, cols - 2)
    cur_col = rng.randint(1, cols - 2)
    cur_row = rng.randint(2, 6)
    piece_color = rng.choice([(56, 189, 248), (250, 204, 21), (168, 85, 247), (74, 222, 128), (248, 113, 113)])

    def draw_board(piece_r: int) -> Image.Image:
        img = Image.new("RGB", (w, h), (13, 17, 23))
        d = ImageDraw.Draw(img)
        d.rectangle([ox - 2, oy - 2, ox + cols * cell + 2, oy + rows_n * cell + 2], outline=(70, 80, 96), width=2)
        for r in range(rows_n - 3, rows_n):
            for c in range(cols):
                if c == gap_col:
                    continue
                x0, y0 = ox + c * cell + 1, oy + r * cell + 1
                d.rectangle([x0, y0, x0 + cell - 2, y0 + cell - 2], fill=(55, 65, 81), outline=(90, 100, 116))
        for dr in (0, 1):
            x0, y0 = ox + cur_col * cell + 1, oy + (piece_r + dr) * cell + 1
            d.rectangle([x0, y0, x0 + cell - 2, y0 + cell - 2], fill=piece_color, outline=(255, 255, 255))
        d.text((18, 18), "TETRIS", fill=(220, 226, 236))
        d.text((18, 38), f"SCORE {rng.randint(100, 9500)}", fill=(148, 163, 184))
        return img

    f1 = draw_board(cur_row - 1)
    f2 = draw_board(cur_row)
    action = "«key!left»" if cur_col > gap_col else ("«key!right»" if cur_col < gap_col else "«key!space»")
    goal = rng.choice([
        "Play Tetris and line up the falling block into the open gap",
        "move the falling Tetris piece into the gap",
        "keep playing Tetris",
    ])
    return f1, f2, goal, action


def render_github_480p_scene(
    rng: random.Random,
) -> tuple[Image.Image, str, str, list[int], str, str]:
    """Renders crisp 864x480 GitHub repo page with Star, Fork, Issues, Releases, Code button!"""
    w, h = 864, 480
    dark = rng.random() < 0.72
    bg = (13, 17, 23) if dark else (255, 255, 255)
    hdr = (22, 27, 34) if dark else (246, 248, 250)
    fg = (240, 246, 252) if dark else (31, 35, 40)
    muted = (139, 148, 158) if dark else (101, 109, 118)
    border = (48, 54, 61) if dark else (208, 215, 222)
    pill_bg = (33, 38, 45) if dark else (246, 248, 250)

    img = Image.new("RGB", (w, h), bg)
    d = ImageDraw.Draw(img)
    owner = rng.choice(["AliSharjeell", "ggml-org", "openai", "rust-lang", "vercel"])
    repo = rng.choice(["BUADive", "llama.cpp", "OpenBUA", "rune", "next.js"])
    stars = rng.choice([12, 87, 613, 1420, 9840, 42100])
    forks = rng.choice([4, 19, 68, 340, 2100])
    issues_n = rng.choice([3, 7, 14, 42, 128])
    releases_n = rng.choice([1, 4, 6, 12, 25])

    # Top nav bar + tabs
    d.rectangle([0, 0, w, 46], fill=hdr)
    d.text((22, 16), f"{owner} / {repo}", fill=fg)
    d.rounded_rectangle([320, 10, 560, 36], radius=6, fill=bg, outline=border)
    d.text((332, 17), "Type / to search", fill=muted)

    # Repo tabs row
    tabs = [("Code", 22, 84), (f"Issues ({issues_n})", 96, 192), ("Pull requests", 204, 310), ("Actions", 322, 392)]
    for lbl, tx1, tx2 in tabs:
        d.text((tx1 + 8, 60), lbl, fill=fg)
    d.line([(0, 82), (w, 82)], fill=border)

    # Right action pills: Watch | Fork | Starred
    sy = rng.randint(94, 114)
    sx = rng.randint(690, 745)
    sw, sh = 104, 28
    d.rounded_rectangle([sx - 216, sy, sx - 118, sy + sh], radius=6, fill=pill_bg, outline=border)
    d.text((sx - 204, sy + 8), "Watch 5", fill=fg)
    d.rounded_rectangle([sx - 110, sy, sx - 10, sy + sh], radius=6, fill=pill_bg, outline=border)
    d.text((sx - 98, sy + 8), f"Fork {forks}", fill=fg)
    d.rounded_rectangle([sx, sy, sx + sw, sy + sh], radius=6, fill=pill_bg, outline=(250, 204, 21))
    d.text((sx + 10, sy + 8), f"Starred {stars}", fill=(250, 204, 21) if dark else (154, 103, 0))

    # Green "<> Code" button
    gx1, gy1, gx2, gy2 = 510, 140, 598, 168
    d.rounded_rectangle([gx1, gy1, gx2, gy2], radius=6, fill=(35, 134, 54), outline=(46, 160, 67))
    d.text((gx1 + 16, gy1 + 8), "<> Code", fill=(255, 255, 255))

    # File list on left
    for r_i, fname in enumerate(["crates/", "docs/", "training/", "Cargo.toml", "README.md"]):
        ry = 184 + r_i * 38
        d.rectangle([22, ry, 598, ry + 36], fill=bg, outline=border)
        d.text((36, ry + 12), fname, fill=fg)

    # Right sidebar: About + Releases
    d.text((628, 144), "About", fill=fg)
    d.text((628, 166), "Pure-Rust real-time desktop agent", fill=muted)
    rel_y = rng.randint(235, 285)
    rel_box = (624, rel_y, 820, rel_y + 52)
    d.rectangle(rel_box, fill=bg, outline=border)
    d.text((634, rel_y + 10), f"Releases ({releases_n})", fill=fg)
    d.text((634, rel_y + 30), "v5.0.0 Latest", fill=(63, 185, 80))

    targets = [
        ("highlight how many stars it has", "annotate", (sx, sy, sx + sw, sy + sh)),
        ("show me the star count without clicking", "annotate", (sx, sy, sx + sw, sy + sh)),
        ("highlight the Releases section", "annotate", rel_box),
        ("show me where Releases is", "annotate", rel_box),
        ("click the Issues tab", "click", (96, 52, 192, 80)),
        ("click the green Code button", "click", (gx1, gy1, gx2, gy2)),
        ("click Fork", "click", (sx - 110, sy, sx - 10, sy + sh)),
    ]
    speech, verb, (bx1, by1, bx2, by2) = rng.choice(targets)
    bn = [
        clamp_1000(bx1 / w * 1000),
        clamp_1000(by1 / h * 1000),
        clamp_1000(bx2 / w * 1000),
        clamp_1000(by2 / h * 1000),
    ]
    cx, cy = (bn[0] + bn[2]) // 2, (bn[1] + bn[3]) // 2
    ril = f"«{verb}!{cx},{cy}»"
    view = f"GitHub repo {owner}/{repo}"
    visible = f"Code/Issues ({issues_n})/PRs tabs, Starred {stars}, Fork {forks}, <> Code button, Releases ({releases_n}) v5.0.0"
    return img, speech, ril, bn, view, visible


def render_chess_board_scene(rng: random.Random) -> tuple[Image.Image, str, str, list[int], str, str]:
    """Renders crisp 640x384 Chess board with labeled files a-h & ranks 1-8 for visual square targeting."""
    w, h = 640, 384
    img = Image.new("RGB", (w, h), (38, 36, 33))
    d = ImageDraw.Draw(img)
    sq = 40
    ox = rng.randint(60, 180)
    oy = 32
    files = "abcdefgh"
    light = (238, 238, 210)
    dark = (118, 150, 86)

    for r in range(8):
        for c in range(8):
            x0, y0 = ox + c * sq, oy + r * sq
            d.rectangle([x0, y0, x0 + sq, y0 + sq], fill=light if (r + c) % 2 == 0 else dark)
            if r == 7:
                d.text((x0 + sq - 10, y0 + sq - 12), files[c], fill=(40, 40, 40))
            if c == 0:
                d.text((x0 + 3, y0 + 3), str(8 - r), fill=(40, 40, 40))

    # Draw simple high-contrast piece markers on standard rows
    for c in range(8):
        for row_i, col in [(0, (20, 20, 20)), (1, (35, 35, 35)), (6, (250, 250, 250)), (7, (240, 240, 240))]:
            cx0 = ox + c * sq + sq // 2
            cy0 = oy + row_i * sq + sq // 2
            d.ellipse([cx0 - 11, cy0 - 11, cx0 + 11, cy0 + 11], fill=col, outline=(120, 120, 120))

    tc = rng.randint(0, 7)
    tr = rng.randint(0, 7)
    sq_name = f"{files[tc]}{8 - tr}"
    x1, y1 = ox + tc * sq, oy + tr * sq
    x2, y2 = x1 + sq, y1 + sq
    bn = [clamp_1000(x1 / w * 1000), clamp_1000(y1 / h * 1000), clamp_1000(x2 / w * 1000), clamp_1000(y2 / h * 1000)]
    cx, cy = (bn[0] + bn[2]) // 2, (bn[1] + bn[3]) // 2
    if rng.random() < 0.25:
        speech = f"highlight square {sq_name} on the chess board"
        ril = f"«annotate!{cx},{cy}»"
    else:
        speech = rng.choice([f"click square {sq_name}", f"select chess square {sq_name}", f"click {sq_name}"])
        ril = f"«click!{cx},{cy}»"
    return img, speech, ril, bn, "Chess.com board", "8x8 chess board files a-h ranks 1-8 with white and black pieces"


def render_loading_vs_ready_pair(rng: random.Random) -> tuple[Image.Image, Image.Image, str, str]:
    w, h = 512, 288
    still_loading = rng.random() < 0.5
    btn_x = rng.randint(150, 310)
    btn_y = rng.randint(110, 195)
    btn_w, btn_h = 122, 36
    btn_lbl = rng.choice(["Play Now", "Continue", "Download", "Submit", "Open Video"])

    def spinner_frame(angle_offset: int) -> Image.Image:
        img = Image.new("RGB", (w, h), (18, 18, 22))
        d = ImageDraw.Draw(img)
        cx, cy = w // 2, h // 2
        d.arc([cx - 24, cy - 24, cx + 24, cy + 24], start=angle_offset, end=angle_offset + 250, fill=(56, 189, 248), width=4)
        d.text((cx - 34, cy + 36), "LOADING...", fill=(180, 188, 200))
        return img

    f1 = spinner_frame(rng.randint(0, 120))
    if still_loading:
        f2 = spinner_frame(rng.randint(150, 320))
        return f1, f2, f"Click {btn_lbl} once the page loads", "«wait_speech!»"

    f2 = Image.new("RGB", (w, h), (18, 18, 22))
    d = ImageDraw.Draw(f2)
    d.rounded_rectangle([btn_x, btn_y, btn_x + btn_w, btn_y + btn_h], radius=6, fill=(37, 99, 235), outline=(147, 197, 253))
    d.text((btn_x + 18, btn_y + 11), btn_lbl, fill=(255, 255, 255))
    cx = clamp_1000((btn_x + btn_w / 2) / w * 1000)
    cy = clamp_1000((btn_y + btn_h / 2) / h * 1000)
    return f1, f2, f"Click {btn_lbl} once the page loads", f"«click!{cx},{cy}»"


def render_paint_verify_pair(rng: random.Random) -> tuple[Image.Image, Image.Image, str, str]:
    w, h = 512, 288
    unfilled = rng.random() < 0.65
    img1 = Image.new("RGB", (w, h), (255, 255, 255))
    d1 = ImageDraw.Draw(img1)
    d1.rectangle([160, 128, 352, 240], outline=(0, 0, 0), width=3)
    d1.polygon([(160, 128), (256, 56), (352, 128)], outline=(0, 0, 0), width=3)

    img2 = img1.copy()
    d2 = ImageDraw.Draw(img2)
    d2.polygon([(163, 126), (256, 59), (349, 126)], fill=(220, 38, 38), outline=(0, 0, 0))
    if not unfilled:
        d2.rectangle([163, 131, 349, 237], fill=(250, 204, 21), outline=(0, 0, 0))
        return img1, img2, "Check if the house roof is red and wall is yellow", '«done!"Roof is red and wall is yellow"»'

    cx = clamp_1000(256 / w * 1000)
    cy = clamp_1000(184 / h * 1000)
    return img1, img2, "Fill the remaining white front wall of the house", f"«click!{cx},{cy}»"


def build_synthetic_scenes_and_stream(
    rng: random.Random,
    img_dir: Path,
    n_stream: int = 3200,
    n_gh: int = 1200,
    n_chess: int = 900,
) -> tuple[list[dict], list[dict], list[dict], list[dict], list[dict], list[dict]]:
    """Returns `(vis_tr, vis_va, str_tr, str_va, eye_tr, eye_va)`."""
    vis_tr, vis_va = [], []
    str_tr, str_va = [], []
    eye_tr, eye_va = [], []

    print(f"[build_v2] Synthesizing {n_gh} 480p GitHub + {n_chess} Chess + {n_stream} 2-frame stream rows...", flush=True)
    val_gh = min(80, max(1, n_gh // 12))
    for i in range(n_gh):
        img, speech, ril, bbox, view, visible = render_github_480p_scene(rng)
        rel = f"imgs/gh480_{i:05d}.jpg"
        save_resized_jpeg(img, img_dir / rel, max_edge=896, quality=92)
        row = make_ril_row(
            "vision_ril", "synth_gh480", VISION_RIL_SYSTEM,
            f'<image>\nSPEECH[final]: "{speech}"', ril, images=[rel], bbox_norm=bbox,
        )
        (vis_va if i < val_gh else vis_tr).append(row)
        if i % 3 == 0:
            er = make_live_eyes_row("eyes_gh_ready", view, speech, view, visible, "ready", rel)
            (eye_va if i < val_gh else eye_tr).append(er)

    val_ch = min(60, max(1, n_chess // 12))
    for i in range(n_chess):
        img, speech, ril, bbox, view, visible = render_chess_board_scene(rng)
        rel = f"imgs/chess_{i:05d}.jpg"
        save_resized_jpeg(img, img_dir / rel, max_edge=640, quality=92)
        row = make_ril_row(
            "vision_ril", "synth_chess", VISION_RIL_SYSTEM,
            f'<image>\nSPEECH[final]: "{speech}"', ril, images=[rel], bbox_norm=bbox,
        )
        (vis_va if i < val_ch else vis_tr).append(row)
        if i % 4 == 0:
            er = make_live_eyes_row("eyes_chess_ready", "Chess.com - Play", speech, view, visible, "ready", rel)
            (eye_va if i < val_ch else eye_tr).append(er)

    val_str = min(180, max(1, n_stream // 12))
    for i in range(n_stream):
        k = i % 4
        if k in (0, 1):
            f1, f2, goal, act = render_tetris_pair(rng)
            cat = "stream_tetris"
        elif k == 2:
            f1, f2, goal, act = render_loading_vs_ready_pair(rng)
            cat = "stream_loading"
        else:
            f1, f2, goal, act = render_paint_verify_pair(rng)
            cat = "stream_paint"
        r1 = f"imgs/str_{i:05d}_a.jpg"
        r2 = f"imgs/str_{i:05d}_b.jpg"
        save_resized_jpeg(f1, img_dir / r1, max_edge=512, quality=88)
        save_resized_jpeg(f2, img_dir / r2, max_edge=512, quality=88)
        # BYTE-IDENTICAL to `onejev.rs::infer_stream_ril`: `<image>\n<image>\nGOAL: "..."`!
        row = make_ril_row(
            "stream_ril", cat, STREAM_RIL_SYSTEM,
            f'<image>\n<image>\nGOAL: "{goal}"', act, images=[r1, r2],
        )
        (str_va if i < val_str else str_tr).append(row)

    return vis_tr, vis_va, str_tr, str_va, eye_tr, eye_va


# ---------------------------------------------------------------------------
# Mode D (Byte-Identical OneJev) + Mode E Blocker/Loading Live Eyes
# ---------------------------------------------------------------------------

def stamp_blocker_overlay(base_img: Image.Image, blocker_kind: str) -> tuple[Image.Image, str, str]:
    """Stamps a crisp realistic overlay and returns `(img, visible_desc, live_eyes_state)`."""
    img = base_img.copy()
    w, h = img.size
    d = ImageDraw.Draw(img)
    box = [w // 5, h // 5, w * 4 // 5, h * 4 // 5]
    if blocker_kind == "popup_modal":
        d.rounded_rectangle(box, radius=10, fill=(24, 24, 28), outline=(140, 140, 155), width=2)
        d.text((box[0] + 18, box[1] + 20), "We value your privacy — Cookie Preferences", fill=(244, 244, 245))
        d.rounded_rectangle([box[0] + 18, box[3] - 42, box[0] + 148, box[3] - 14], radius=5, fill=(37, 99, 235))
        d.text((box[0] + 32, box[3] - 34), "Accept all", fill=(255, 255, 255))
        return img, "Cookie consent modal popup with Accept all button", "popup"
    if blocker_kind == "captcha":
        d.rounded_rectangle(box, radius=10, fill=(250, 250, 252), outline=(180, 184, 190), width=2)
        d.text((box[0] + 20, box[1] + 22), "Verify you are human", fill=(20, 20, 25))
        d.rectangle([box[0] + 24, box[1] + 58, box[0] + 46, box[1] + 80], outline=(80, 80, 90), width=2)
        d.text((box[0] + 58, box[1] + 62), "I'm not a robot", fill=(30, 30, 35))
        return img, "Human verification CAPTCHA checkbox dialog", "blocked"
    if blocker_kind == "login_wall":
        d.rounded_rectangle(box, radius=10, fill=(18, 22, 30), outline=(96, 165, 250), width=2)
        d.text((box[0] + 20, box[1] + 22), "Sign in to continue", fill=(244, 244, 245))
        d.rectangle([box[0] + 20, box[1] + 56, box[2] - 20, box[1] + 86], fill=(32, 38, 48), outline=(90, 96, 110))
        d.text((box[0] + 28, box[1] + 65), "Email or password", fill=(160, 170, 185))
        return img, "Sign-in login wall with Email/password input", "blocked"
    d.rounded_rectangle(box, radius=10, fill=(35, 16, 18), outline=(248, 113, 113), width=2)
    d.text((box[0] + 20, box[1] + 22), "Error: Something went wrong", fill=(254, 202, 202))
    d.text((box[0] + 20, box[1] + 54), "This site can't be reached", fill=(248, 180, 180))
    return img, "Error alert dialog: Something went wrong", "blocked"


def build_onejev_and_blocker_eyes(
    rng: random.Random,
    img_dir: Path,
    bg_pool: list[tuple[str, str, str]],
    n_voice: int = 2800,
    n_visual: int = 2600,
    n_eyes_states: int = 2000,
    max_edge: int = 896,
) -> tuple[list[dict], list[dict], list[dict], list[dict]]:
    oj_tr, oj_va = [], []
    eye_tr, eye_va = [], []

    print(f"[build_v2] Building {n_voice} OneJev voice + {n_visual} OneJev visual + {n_eyes_states} Live Eyes state rows...", flush=True)

    direct_cmds = [
        "Open YouTube and search MrBeast", "Scroll down a bit", "Highlight how many stars it has",
        "Copy the link and paste it in Docs", "Stop everything", "Click the second video",
        "Switch back to GitHub", "Open Paint and draw a house", "Make the roof red instead",
        "Play the Tetris game", "Pause the video", "Can you check my recent repo?",
        "Go to my profile", "Press enter", "Type hello world",
    ]
    side_talk = [
        "Yeah I'll call you back in five minutes mom", "Hold on let me grab some water",
        "Haha did you see that match yesterday?", "Wait where did I put my phone",
        "Dude this coffee is so cold", "Okay see you tonight at seven",
        "Hmm I think it's raining outside", "One second someone's at the door",
        "Yeah bro I already ate lunch", "Nice weather today honestly",
    ]
    windows = [
        "Main: YouTube - Dia", "Untitled document - Google Docs",
        "GitHub - AliSharjeell/BUADive", "Untitled - Paint", "Visual Studio Code",
    ]

    val_v = min(160, max(1, n_voice // 12))
    for i in range(n_voice):
        is_direct = (i % 2) == 0
        utter = rng.choice(direct_cmds if is_direct else side_talk)
        win = rng.choice(windows)
        if i % 3 != 0:
            row = make_onejev_row(
                "onejev_voice_gate",
                {"active_window": win, "transcript": utter},
                "Is the speaker addressing the desktop assistant to perform a computer action?",
                [
                    ("A", "yes", "the statement is true / the answer is yes"),
                    ("B", "no", "the statement is false / the answer is no"),
                ],
                "A" if is_direct else "B",
            )
        else:
            u, gold = rng.choice([
                ("Open YouTube", "A"), ("Go to GitHub", "A"),
                ("Switch back to Google Docs", "B"), ("Go back to my YouTube tab", "B"),
                ("Open Calculator", "C"), ("Launch MS Paint", "C"),
                ("Highlight how many stars it has", "D"), ("Scroll down and find the PDF", "D"),
            ])
            row = make_onejev_row(
                "onejev_nav_route",
                {"active_window": win, "transcript": u},
                "Which fast navigation route best matches this command?",
                [
                    ("A", "open_url", "open a website directly by URL."),
                    ("B", "switch_tab", "switch to an already-open browser tab or window."),
                    ("C", "open_app", "launch a local desktop application."),
                    ("D", "none", "requires full UIA/vision planning instead of a direct launch."),
                ],
                gold,
            )
        (oj_va if i < val_v else oj_tr).append(row)

    blocker_opts = [
        ("A", "none", "No unexpected obstacle; normal target UI is visible."),
        ("B", "popup_modal", "A cookie banner, modal popup, permission dialog, or overlay blocks the target."),
        ("C", "captcha", "A CAPTCHA, bot check, or human verification challenge is visible."),
        ("D", "login_wall", "A sign-in, password, or 2FA wall blocks access."),
        ("E", "error_dialog", "An error alert, crash dialog, or failure message is shown."),
    ]
    noul_opts = [
        ("A", "yes", "the statement is true / the answer is yes"),
        ("B", "no", "the statement is false / the answer is no"),
    ]

    val_vis = min(160, max(1, n_visual // 12))
    for i in range(n_visual):
        if bg_pool:
            base_rel, base_view, base_desc = rng.choice(bg_pool)
            base_img = Image.open(img_dir / base_rel).convert("RGB")
        else:
            base_img = Image.new("RGB", (640, 360), (24, 26, 32))
            base_rel, base_view, base_desc = "", "Desktop", "desktop screen"

        sub = i % 3
        if sub == 0:
            blk_idx = i % 5
            blk_names = ["none", "popup_modal", "captcha", "login_wall", "error_dialog"]
            blk_kind = blk_names[blk_idx]
            gold = ["A", "B", "C", "D", "E"][blk_idx]
            if blk_kind == "none" and base_rel:
                rel = base_rel
            else:
                rel = f"imgs/oj_blk_{i:05d}.jpg"
                ov_img, _, _ = stamp_blocker_overlay(base_img, blk_kind)
                save_resized_jpeg(ov_img, img_dir / rel, max_edge=max_edge, quality=88)
            row = make_onejev_row(
                "onejev_visual_blocker",
                {"goal": base_desc, "last_action": "Clicked element", "screen": "<image>"},
                "Is an unexpected obstacle blocking progress on this screen?",
                blocker_opts, gold, images=[rel],
            )
        elif sub == 1:
            is_loading = (i % 2) == 0
            if is_loading:
                f1, _, _, _ = render_loading_vs_ready_pair(rng)
                rel = f"imgs/oj_load_{i:05d}.jpg"
                save_resized_jpeg(f1, img_dir / rel, max_edge=640, quality=88)
            else:
                rel = base_rel or f"imgs/oj_ready_{i:05d}.jpg"
                if not base_rel:
                    save_resized_jpeg(base_img, img_dir / rel, max_edge=640, quality=88)
            row = make_onejev_row(
                "onejev_visual_loading",
                {"goal": "Open the target page", "last_action": "Opened URL", "screen": "<image>"},
                "Is the target page or app still visibly loading, buffering, or transitioning?",
                noul_opts, "A" if is_loading else "B", images=[rel],
            )
        else:
            is_done = (i % 2) == 0
            if (i % 4) < 2:
                _, f2, _, act = render_paint_verify_pair(rng)
                done_now = act.startswith("«done!")
                rel = f"imgs/oj_paint_{i:05d}.jpg"
                save_resized_jpeg(f2, img_dir / rel, max_edge=640, quality=88)
                goal = "Color the house roof red and front wall yellow"
                gold = "A" if done_now else "B"
            else:
                if is_done and base_rel:
                    rel = base_rel
                    goal = f"Navigate to: {base_desc}"
                    gold = "A"
                else:
                    rel = f"imgs/oj_fail_{i:05d}.jpg"
                    ov_img, _, _ = stamp_blocker_overlay(base_img, rng.choice(["error_dialog", "login_wall"]))
                    save_resized_jpeg(ov_img, img_dir / rel, max_edge=max_edge, quality=88)
                    goal = f"Open and view: {base_desc}"
                    gold = "B"
            row = make_onejev_row(
                "onejev_visual_done",
                {"goal": goal, "last_action": "Executed step", "screen": "<image>"},
                "Has the user's goal already visibly succeeded on this screen?",
                noul_opts, gold, images=[rel],
            )
        (oj_va if i < val_vis else oj_tr).append(row)

    # Mode E `[LIVE EYES]` popup / blocked / loading examples so the observer reliably flags blockers!
    val_es = min(140, max(1, n_eyes_states // 12))
    for i in range(n_eyes_states):
        if bg_pool:
            base_rel, base_view, base_desc = rng.choice(bg_pool)
            base_img = Image.open(img_dir / base_rel).convert("RGB")
        else:
            base_img = Image.new("RGB", (640, 360), (24, 26, 32))
            base_rel, base_view, base_desc = "", "Browser", "page content"

        k = i % 5
        if k == 0:
            f1, _, goal_l, _ = render_loading_vs_ready_pair(rng)
            rel = f"imgs/eyes_load_{i:05d}.jpg"
            save_resized_jpeg(f1, img_dir / rel, max_edge=640, quality=88)
            er = make_live_eyes_row(
                "eyes_loading", base_view, goal_l, base_view,
                "Loading spinner animation and LOADING text", "loading", rel,
            )
        elif k == 1:
            ov_img, ov_desc, st = stamp_blocker_overlay(base_img, "popup_modal")
            rel = f"imgs/eyes_pop_{i:05d}.jpg"
            save_resized_jpeg(ov_img, img_dir / rel, max_edge=max_edge, quality=88)
            er = make_live_eyes_row(
                "eyes_popup", base_view, base_desc[:60], base_view,
                f"{ov_desc} over {base_desc[:60]}", st, rel,
            )
        elif k in (2, 3, 4):
            kind = ["captcha", "login_wall", "error_dialog"][k - 2]
            ov_img, ov_desc, st = stamp_blocker_overlay(base_img, kind)
            rel = f"imgs/eyes_blk_{i:05d}.jpg"
            save_resized_jpeg(ov_img, img_dir / rel, max_edge=max_edge, quality=88)
            er = make_live_eyes_row(
                f"eyes_{kind}", base_view, base_desc[:60], base_view,
                f"{ov_desc} blocking {base_desc[:50]}", st, rel,
            )
        (eye_va if i < val_es else eye_tr).append(er)

    return oj_tr, oj_va, eye_tr, eye_va


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out-dir", type=Path, default=Path("/content/dive_vision_v2_data"))
    ap.add_argument("--seed", type=int, default=42)
    ap.add_argument("--max-edge", type=int, default=896)
    ap.add_argument("--n-dom-synth", type=int, default=7500)
    ap.add_argument("--n-mind2web", type=int, default=3500)
    ap.add_argument("--n-waveui", type=int, default=12000)
    ap.add_argument("--n-showui-desktop", type=int, default=6500)
    ap.add_argument("--n-showui-web-pages", type=int, default=2500)
    ap.add_argument("--n-os-atlas-screens", type=int, default=0)
    ap.add_argument("--signal-groups", type=int, default=0, help="Optional v3 temporal groups (6 rows each)")
    ap.add_argument("--n-stream", type=int, default=3200)
    ap.add_argument("--n-gh-highlight", type=int, default=1200)
    ap.add_argument("--n-chess", type=int, default=900)
    ap.add_argument("--n-onejev-voice", type=int, default=2800)
    ap.add_argument("--n-onejev-visual", type=int, default=2600)
    ap.add_argument("--n-eyes-states", type=int, default=2000)
    args = ap.parse_args()

    rng = random.Random(args.seed)
    args.out_dir.mkdir(parents=True, exist_ok=True)

    dom_tr, dom_va = build_dom_ril_rows(rng, args.n_dom_synth, args.n_mind2web)
    vis_tr, vis_va, eyes_r_tr, eyes_r_va, fov_val, bg_pool = load_real_gui_grounding_v2(
        rng, args.out_dir, args.n_waveui, args.n_showui_desktop, args.n_showui_web_pages, args.max_edge
    )
    oa_tr, oa_va, oa_e_tr, oa_e_va, oa_fov, oa_bg = load_os_atlas_desktop(
        rng, args.out_dir, args.n_os_atlas_screens, args.max_edge
    )
    vis_tr.extend(oa_tr)
    vis_va.extend(oa_va)
    eyes_r_tr.extend(oa_e_tr)
    eyes_r_va.extend(oa_e_va)
    fov_val.extend(oa_fov)
    bg_pool.extend(oa_bg)
    svis_tr, svis_va, str_tr, str_va, seye_tr, seye_va = build_synthetic_scenes_and_stream(
        rng, args.out_dir, args.n_stream, args.n_gh_highlight, args.n_chess
    )
    oj_tr, oj_va, beye_tr, beye_va = build_onejev_and_blocker_eyes(
        rng, args.out_dir, bg_pool, args.n_onejev_voice, args.n_onejev_visual, args.n_eyes_states, args.max_edge
    )

    train_all = dom_tr + vis_tr + svis_tr + str_tr + oj_tr + eyes_r_tr + seye_tr + beye_tr
    val_all = dom_va + vis_va + svis_va + str_va + oj_va + eyes_r_va + seye_va + beye_va
    rng.shuffle(train_all)
    rng.shuffle(val_all)

    if args.signal_groups > 0:
        from temporal_pairs import build_pairs
        train_all.extend(build_pairs(args.out_dir, args.signal_groups, args.seed, False))
        val_all.extend(build_pairs(args.out_dir, max(1, args.signal_groups // 10), args.seed, True))
        random.Random(args.seed).shuffle(train_all)

    def write_jsonl(path: Path, items: list[dict]) -> None:
        with path.open("w", encoding="utf-8") as f:
            for it in items:
                f.write(json.dumps(it, ensure_ascii=False) + "\n")

    write_jsonl(args.out_dir / "train.jsonl", train_all)
    write_jsonl(args.out_dir / "val.jsonl", val_all)
    write_jsonl(args.out_dir / "val_foveated.jsonl", fov_val)

    # Calibration corpus covering DOM RIL + OneJev + Live Eyes text distributions!
    calib_lines = []
    for it in (dom_tr[:350] + oj_tr[:180] + (eyes_r_tr + beye_tr)[:120]):
        if it["mode"] == "onejev":
            calib_lines.append(
                f"<|im_start|>system\n{it['system']}<|im_end|>\n"
                f"<|im_start|>user\n{it['user']}<|im_end|>\n"
                f"<|im_start|>assistant\n<think>\n\n</think>\n\n{it['target']}<|im_end|>"
            )
        else:
            calib_lines.append(
                f"<|im_start|>system\n{it['system']}<|im_end|>\n"
                f"<|im_start|>user\n{it['user']}<|im_end|>\n"
                f"<|im_start|>assistant\n<think>\n\n</think>\n{it['target']}<|im_end|>"
            )
    (args.out_dir / "imatrix_calib.txt").write_text("\n\n".join(calib_lines), encoding="utf-8")

    by_mode: dict[str, int] = {}
    for r in train_all:
        by_mode[r["mode"]] = by_mode.get(r["mode"], 0) + 1
    stats = {
        "version": "v2",
        "max_edge": args.max_edge,
        "train_total": len(train_all),
        "val_total": len(val_all),
        "foveated_val": len(fov_val),
        "train_by_mode": by_mode,
        "bg_pool": len(bg_pool),
    }
    (args.out_dir / "dataset_stats.json").write_text(json.dumps(stats, indent=2))
    print("[build_v2] DONE:", json.dumps(stats, indent=2), flush=True)


if __name__ == "__main__":
    main()

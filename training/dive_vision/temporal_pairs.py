"""Optional v3 curriculum. Synthetic paired scenes only, no arena assets."""
import random
from collections import Counter
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

from vision_schema import STREAM_RIL_SYSTEM, parse_ril, parse_xy


def build_pairs(root: Path, groups: int, seed: int, held_out: bool):
    """Keep all counterfactuals of a scene together, split by vocabulary and layout."""
    rng = random.Random(seed + int(held_out))
    directory = Path("imgs") / ("signal_val" if held_out else "signal_train")
    (root / directory).mkdir(parents=True, exist_ok=True)
    font = ImageFont.load_default(size=17)
    for group in range(groups):
        names = rng.sample(["Mint", "Plum", "Lime", "Pear"] if held_out else
                           ["Blue", "Red", "Gold", "Rose", "Gray", "Sky"], 2)
        off, on = rng.choice([("Idle", "Active"), ("Muted", "Live")] if held_out
                             else [("Low", "High"), ("Cold", "Warm"), ("Busy", "Free")])
        bg, fg = rng.choice([("#161616", "white"), ("#fafafa", "black")])
        target = rng.randrange(2)
        x = rng.randint(35, 110) if held_out else rng.randint(390, 450)
        y = rng.randint(88, 125)
        goal = f"Tap Mark for {names[target]} only when it changes from {off} to {on}."
        frames = {}
        for tick in (0, 1):
            for mask in range(4):
                im = Image.new("RGB", (512, 288), bg)
                draw = ImageDraw.Draw(im)
                draw.text((20, 18), f"Monitor   {group:04d}   /   {tick}     Legend: {off} - {on}", fg, font)
                for i, name in enumerate(names):
                    cy = y + 88 * i
                    state = on if mask & (1 << i) else off
                    draw.text((190 if held_out else 42, cy), f"{name}     {state}", fg, font, anchor="lm")
                    draw.rounded_rectangle((x-34, cy-18, x+34, cy+18), 6, outline=fg)
                    draw.text((x, cy), "Mark", fg, font, anchor="mm")
                path = directory / f"{group}_{tick}_{mask}.png"
                im.save(root / path)
                frames[tick, mask] = path.as_posix()
        bit = 1 << target
        other = 3 ^ bit
        # Identical final frames with different histories require opposite answers.
        for kind, prev, curr in [
            ("rise", 0, bit), ("steady", bit, bit), ("other", 0, other),
            ("fall", bit, 0), ("both", 0, 3), ("swap", other, bit),
        ]:
            hit = not (prev & bit) and (curr & bit)
            cx, cy = round(x * 1000 / 512), round((y + 88 * target) * 1000 / 288)
            action = f"«click!{cx},{cy}»" if hit else "«noop!»"
            assert parse_ril(action), action
            yield dict(mode="stream_ril", category=f"signal_{kind}", system=STREAM_RIL_SYSTEM,
                       user=f'<image>\n<image>\nGOAL: "{goal}"', target=action,
                       images=[frames[0, prev], frames[1, curr]])


def score_signal(prediction, target):
    """Count errors separately so always abstaining cannot win."""
    steps = parse_ril(prediction, allow_missing_open=False)
    pending = target == "«noop!»"
    stats = Counter({"negative" if pending else "positive": 1})
    if not steps or len(steps) != 1:
        stats["invalid"] += 1
        return stats
    step = steps[0]
    if pending:
        if step.verb == "noop":
            stats["correct_hold"] += 1
        elif step.verb in ("stop", "escalate", "done", "wait_speech"):
            stats["other"] += 1
        else:
            stats["false_release"] += 1
    elif step.verb != "click":
        stats["missed"] += 1
    else:
        point = parse_xy(step.arg)
        if point is None:
            stats["invalid"] += 1
            return stats
        x, y = point
        cx, cy = parse_xy(parse_ril(target)[0].arg)
        # Conservative interior of the 68 x 36 px rounded button.
        stats["hit" if abs(x-cx) <= 60 and abs(y-cy) <= 55 else "wrong_target"] += 1
    return stats

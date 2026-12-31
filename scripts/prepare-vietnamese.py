# /// script
# requires-python = ">=3.11,<3.13"
# dependencies = [
#   "torch>=2.6,<3", "numpy==2.2.6", "numba==0.61.2", "gguf>=0.17,<1", "safetensors>=0.5,<1",
#   "huggingface-hub>=1.5,<2", "librosa>=0.11,<1",
#   "jinja2>=3.1,<4", "protobuf>=4.25", "sentencepiece>=0.2",
# ]
# ///
"""One-time Windows conversion. No model-supplied Python or pickle is loaded."""
import argparse
import hashlib
import runpy
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
from tqdm.auto import tqdm
from urllib.request import urlopen

from huggingface_hub import HfApi, hf_hub_download

CONVERTER = "fcdf11ce393741db1bf7a84c9d3b6d74c6684866"  # transcribe.cpp v0.6.0
MODELS = {
    "cohere": ("agutuyen/AGUSR-cohere-transcribe-2-nano-vi-en",
               "CohereLabs/cohere-transcribe-2.0-nano", "cohere_v2", "cohere-transcribe-2.0-nano"),
    "qwen": ("hynt/Qwen3-ASR-Enhanced-0.6B", "Qwen/Qwen3-ASR-0.6B", "qwen3_asr", "qwen3-asr-0.6b"),
}


# Immutable source checkpoint, its SHA-256 and the matching upstream metadata.
PINS = {
    "cohere": ("473c8f51fe127b7aeb8a4604cbcbfed7e16a85e2",
               "a126b2f43187ce1831afbaf71f903be8bfea2582241ced0ffb812cdcbf184a85",
               "d99838e261282b5198596c33d7a106ca66230ff0"),
    "qwen": ("6362c7389ac55a6ab9cbff8bbc1c8b2fc9fbec3c",
             "84cbb01570ad9b75a2bcafddc950d500b9584b3249e2518b3d9b597e7008cd91",
             "5eb144179a02acc5e5ba31e748d22b0cf3e303b0"),
}


class ModelProgress(tqdm):
    """Emit one short record per sample, even when uv has no terminal."""
    def __init__(self, *args, **kwargs):
        kwargs.pop("name", None)
        kwargs["disable"] = False
        super().__init__(*args, **kwargs)
        self.sample = (time.monotonic(), self.n)

    def display(self, *args, **kwargs):
        pass

    def update(self, n=1):
        result = super().update(n)
        now = time.monotonic()
        elapsed = now - self.sample[0]
        if self.total and (elapsed >= 0.25 or self.n >= self.total):
            speed = max(0, self.n - self.sample[1]) / max(0.001, elapsed)
            print(f"BUA bytes {int(self.n)} {int(self.total)} {int(speed)}", flush=True)
            self.sample = (now, self.n)
        return result


def cohere_weights(script, src, stage):
    # Preserve the native frontend, tokenizer and alignment tables. Write every
    # learned tensor through transcribe.cpp's own mapping into a private copy.
    import numpy as np
    from gguf import GGUFReader
    from safetensors import safe_open
    print("BUA template", flush=True)
    template = hf_hub_download("handy-computer/cohere-transcribe-2.0-nano-gguf",
                               "cohere-transcribe-2.0-nano-BF16.gguf",
                               revision="e964315c3683c5c767418452ccce0819f455ac11", token=False, tqdm_class=ModelProgress)
    print("BUA convert", flush=True)
    shutil.copyfile(template, stage)
    converter = runpy.run_path(str(script))
    mapping = converter["tensor_map"](converter["read_hparams"](src))
    reader = GGUFReader(str(stage), mode="r+")
    targets = {t.name: t for t in reader.tensors}
    with safe_open(str(src / "model.safetensors"), framework="pt") as weights:
        names = set(weights.keys())
        for name, dst, transform, shape in mapping:
            candidates = [n for n in names if n == name or n.endswith("." + name)]
            if len(candidates) != 1:
                import re
                keys = sorted({re.sub(r"[.]\d+[.]", ".N.", n) for n in names})
                print("Checkpoint keys", keys[:120], flush=True)
                raise ValueError(f"Missing or ambiguous tensor {name}")
            tensor = weights.get_tensor(candidates[0])
            if tuple(tensor.shape) != shape:
                raise ValueError(f"Unexpected shape for {name}")
            values = tensor.float().numpy()
            if transform:
                values = transform(values)
            target = targets.pop(dst)
            encoded, _ = converter["encode_for_gguf"](np.ascontiguousarray(values), target.tensor_type)
            raw = encoded.tobytes()
            if len(raw) != target.n_bytes or tuple(target.shape[::-1]) != values.shape:
                raise ValueError(f"Incompatible GGUF tensor {dst}")
            reader.data[target.data_offset:target.data_offset + target.n_bytes] = np.frombuffer(raw, dtype=np.uint8)
    if set(targets) != {"frontend.mel_filterbank", "frontend.window"}:
        raise ValueError(f"Unmapped Cohere tensors: {list(targets)[:4]}")
    reader.data.flush()
    print(f"Converted {len(mapping)} Cohere tensors", flush=True)


def prepare(key, out):
    repo, base, arch, variant = MODELS[key]
    api = HfApi(token=False)
    rev, digest, base_rev = PINS[key]
    info = api.model_info(repo, revision=rev, files_metadata=True)
    weights = next((f for f in info.siblings if f.rfilename == "model.safetensors"), None)
    if not weights or not weights.lfs:
        raise ValueError(f"Expected full model.safetensors in {repo}")
    print(f"{repo}@{info.sha} {weights.lfs.sha256}", flush=True)
    # Only use the upstream architecture and tokenizer, never a custom processor.
    metadata = api.model_info(base, revision=base_rev)
    print(f"{base}@{metadata.sha}", flush=True)
    files = {"config.json", "generation_config.json", "processor_config.json", "preprocessor_config.json",
             "tokenizer.json", "tokenizer_config.json", "vocab.json", "merges.txt", "chat_template.json",
             "chat_template.jinja", "special_tokens_map.json", "added_tokens.json", "alignment_tokenizer/tokenizer.json"}
    out.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=out.parent, ignore_cleanup_errors=True) as tmp:
        root = Path(tmp)
        src = root / "weights"
        src.mkdir()
        for f in metadata.siblings:
            if f.rfilename in files:
                cached = hf_hub_download(base, f.rfilename, revision=metadata.sha, token=False)
                dest = src / f.rfilename
                dest.parent.mkdir(exist_ok=True)
                shutil.copyfile(cached, dest)
        print("BUA weights", flush=True)
        source = hf_hub_download(repo, weights.rfilename, revision=info.sha, token=False, tqdm_class=ModelProgress)
        print("BUA verify", flush=True)
        with open(source, "rb") as stream:
            if hashlib.file_digest(stream, "sha256").hexdigest() != digest:
                raise ValueError(f"SHA-256 mismatch for {repo}")
        print("BUA convert", flush=True)
        import torch
        from safetensors.torch import load_file, save_file
        tensors = load_file(source, device="cpu")
        # The converter accepts BF16 only. Preserve integer tracking buffers.
        for name in list(tensors):
            tensor = tensors[name]
            if tensor.is_floating_point() and tensor.dtype != torch.bfloat16:
                tensors[name] = tensor.bfloat16()
        save_file(tensors, src / "model.safetensors")
        del tensors, tensor
        scripts = root / "scripts"
        (scripts / "lib").mkdir(parents=True)
        converter = f"convert-{arch}.py"
        for name in [converter, "lib/gguf_common.py", "lib/hf_source.py"]:
            url = f"https://raw.githubusercontent.com/handy-computer/transcribe.cpp/{CONVERTER}/scripts/{name}"
            with urlopen(url, timeout=60) as response:
                (scripts / name).write_bytes(response.read())
        stage = root / "converted.gguf"
        if key == "cohere":
            cohere_weights(scripts / converter, src, stage)
        else:
            subprocess.run([sys.executable, "-X", "utf8", str(scripts / converter), str(src), str(stage),
                            "--variant", variant, "--repo-id", repo], cwd=root, check=True,
                           env={**os.environ, "HF_HUB_OFFLINE": "1", "PYTHONUTF8": "1"})
        with stage.open("rb") as stream:
            if stream.read(4) != b"GGUF" or stage.stat().st_size < 100_000_000:
                raise ValueError("Invalid GGUF output")
        if out.exists():
            raise FileExistsError(out)
        stage.rename(out)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("model", choices=MODELS)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    if not sys.flags.utf8_mode:
        sys.exit(subprocess.call([sys.executable, "-X", "utf8", *sys.argv]))
    try:
        prepare(args.model, args.output.resolve())
    except Exception as exc:
        # Avoid passing signed CDN query parameters to the UI.
        reason = str(exc).split("?", 1)[0].replace(chr(10), " ")
        sys.exit(f"{type(exc).__name__}: {reason[:350]}")

# /// script
# requires-python = ">=3.11,<3.13"
# dependencies = [
#   "torch>=2.6,<3", "numpy==2.2.6", "numba==0.61.2", "gguf>=0.17,<1", "safetensors>=0.5,<1",
#   "transformers>=5.24,<6", "huggingface-hub>=1.5,<2", "librosa>=0.11,<1",
#   "jinja2>=3.1,<4", "protobuf>=4.25", "sentencepiece>=0.2",
# ]
# ///
"""One-time Windows conversion. No model-supplied Python or pickle is loaded."""
import argparse
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
from urllib.request import urlopen

from huggingface_hub import HfApi, hf_hub_download

CONVERTER = "fcdf11ce393741db1bf7a84c9d3b6d74c6684866"  # transcribe.cpp v0.6.0
MODELS = {
    "cohere": ("agutuyen/AGUSR-cohere-transcribe-2-nano-vi-en",
               "CohereLabs/cohere-transcribe-2.0-nano", "cohere_v2", "cohere-transcribe-2.0-nano"),
    "qwen": ("hynt/Qwen3-ASR-Enhanced-0.6B", "Qwen/Qwen3-ASR-0.6B", "qwen3_asr", "qwen3-asr-0.6b"),
}


def prepare(key, out):
    repo, base, arch, variant = MODELS[key]
    api = HfApi(token=False)
    info = api.model_info(repo, files_metadata=True)
    weights = next((f for f in info.siblings if f.rfilename == "model.safetensors"), None)
    if not weights or not weights.lfs:
        raise ValueError(f"Expected full model.safetensors in {repo}")
    print(f"{repo}@{info.sha} {weights.lfs.sha256}", flush=True)
    # Only use the upstream architecture and tokenizer, never a custom processor.
    metadata = api.model_info(base)
    print(f"{base}@{metadata.sha}", flush=True)
    files = {"config.json", "generation_config.json", "processor_config.json", "preprocessor_config.json",
             "tokenizer.json", "tokenizer_config.json", "vocab.json", "merges.txt", "chat_template.json",
             "chat_template.jinja", "special_tokens_map.json", "added_tokens.json", "alignment_tokenizer/tokenizer.json"}
    out.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=out.parent) as tmp:
        root = Path(tmp)
        src = root / "weights"
        src.mkdir()
        for f in metadata.siblings:
            if f.rfilename in files:
                cached = hf_hub_download(base, f.rfilename, revision=metadata.sha, token=False)
                dest = src / f.rfilename
                dest.parent.mkdir(exist_ok=True)
                shutil.copyfile(cached, dest)
        source = hf_hub_download(repo, weights.rfilename, revision=info.sha, token=False)
        with open(source, "rb") as stream:
            if hashlib.file_digest(stream, "sha256").hexdigest() != weights.lfs.sha256:
                raise ValueError(f"SHA-256 mismatch for {repo}")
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
    prepare(args.model, args.output.resolve())

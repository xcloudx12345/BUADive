# GIPFormer Vietnamese speech recognition

BUADive offers GIPFormer 1.5 Streaming, 68M parameters, as an optional Vietnamese speech recognition model on Windows x64. Choose **GIPFormer 1.5 (Tiếng Việt · INT8)** in Settings → Voice and install its voice pack. Existing speech model selections stay unchanged.

The pack uses the streaming ONNX INT8 encoder, decoder and joiner from G-Group AI Lab at revision `47cc0a000218901e012ac84fa7d176e2b5916e8a`. Inference runs locally through sherpa-onnx 2.0.4 on CPU, with 16 kHz mono audio and 80-dimensional features. Audio remains on the computer.

Downloads report percentage, transferred bytes, speed and failure details through the existing installer. Every downloaded file has a pinned size and SHA-256 digest. The installer opens the native recognizer before activating the model. It uses the application's pinned ONNX Runtime for both recognition and Silero VAD.

The voice worker supplies partial recognition results to the existing steering pipeline. Its VAD owns sentence boundaries. Finalization appends one second of silence to flush the streaming encoder, then releases the sentence stream. Disabling voice or unloading an idle model releases the recognizer.

## License and attribution

GIPFormer is developed by G-Group AI Lab and licensed under **CC BY-NC 4.0**. Commercial use requires appropriate permission from the rights holder. The settings page displays the noncommercial limitation. The model card with its attribution and license link is retained in the downloaded voice pack.

- Project and inference reference — https://github.com/ggroup-ai-lab/gipformer
- Model and license — https://huggingface.co/g-group-ai-lab/gipformer1.5-68M-rnnt-streaming
- License terms — https://creativecommons.org/licenses/by-nc/4.0/
- Runtime API — https://github.com/k2-fsa/sherpa-onnx/tree/v2.0.4

The dynamic C ABI declarations follow sherpa-onnx 2.0.4, distributed under Apache-2.0. Its license is preserved in `docs/third-party/sherpa-onnx-LICENSE.txt` and copied into the installed pack. Model weights are downloaded when the user chooses Install.

## Verification

Workspace tests cover model selection, file identification, pinned downloads and missing-pack errors. The Windows installer workflow also downloads the optional pack into a temporary directory, opens the native recognizer, checks silence and reset behavior, and transcribes a pinned official speech fixture with partial results. This does not use the computer's microphone or operate desktop controls.

## Selected upstream fixes

Two fixes from AliSharjeell/BUADive were ported with their original behavior and tests.

- `80619f2440e5f38513082db5c9f40dd5a1324a04` refreshes the speech status after model loads, including repeated failures and disabled voice.
- `da410b2cc61867d40bdde5bdc7fa12cbf108488a` binds local model helper processes to a Windows Job Object so they exit with BUADive. Its shared process helper is used by both local model launchers.

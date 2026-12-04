# Third-party notice

Kairo vendors `ppocr-rs` 0.7.3, published under Apache-2.0, for local PP-OCR inference. Its upstream repository is https://github.com/dariofinardi/PaddleOCR-OCR-rs. The local compatibility patch uses Kairo's existing ONNX Runtime 2.0.0-rc.10 and CPU execution provider only. The upstream model downloader is omitted; Kairo's hash-pinned Settings → Engines downloader supplies model files. See `LICENSE-APACHE`.

The downloaded detector, recognizer and character dictionary come from the official PaddlePaddle repositories. Their source revisions and SHA-256 checks are recorded in `config/models.json`; the model files are Apache-2.0. They are optional, downloaded explicitly in Settings → Engines, and are not bundled with Kairo.

# ADR-0026: Screenshot and sampled video text search

- **Status:** Accepted
- **Date:** 2026-12-03

## Decision

Use the optional PP-OCRv6 tiny ONNX detector and recognizer to extract visible text from supported local images and sampled video frames. Run inference in Kairo's existing AppContainer parser worker with the workspace ONNX Runtime CPU backend. Users install the hash-pinned 6.3 MB model through Settings → Engines; Kairo never bundles the model or sends media to a service.

Index extracted text as ordinary sections so existing keyword and meaning search, category grouping, snippet highlighting, and source navigation continue to apply. Store video timestamps in each section heading so results link to the frame time.

## Limits

- Images are bounded to 50 MB, 40 megapixels, and 8192 pixels per dimension; the OCR input is downscaled to at most 2048 pixels per dimension.
- Videos use Windows Media Foundation codecs and at most 30 evenly distributed frames, with a 2048-pixel OCR edge limit. Text between sampled frames can be missed.
- Extract visible text only. This does not identify pictured objects or transcribe audio, and does not add OCR for scanned PDF pages.
- If the optional model is absent, image and video names remain searchable and media content is retried after the engine is installed.
- Every model file is pinned by repository revision, size, and SHA-256. The worker receives read access only to that verified model directory; media bytes continue to enter over the existing bounded parser pipe.

## Licensing

The vendored `ppocr-rs` source and the downloaded PaddlePaddle PP-OCRv6 tiny assets are Apache-2.0. See `vendor/ppocr-rs/KAIRO-NOTICE.md` and the pinned model entries in `config/models.json`.

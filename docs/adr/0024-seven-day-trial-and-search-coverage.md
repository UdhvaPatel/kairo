# ADR-0024: Local trial and universal search coverage

- **Status:** accepted for desktop v0.1
- **Date:** 2026-12-03
- **Builds on:** ADR-0019 (offline licence keys), ADR-0020 (plans), ADR-0023 (text allowance), ADR-0017 (Kairo design)

## Context

Kairo has signed offline licences and no account or billing service. Starter previously excluded Indic-script passages and treated multilingual search as a Plus feature. The parser worker handles documents and plain text, but the default indexer excludes images and the project has no configured vision encoder.

## Decisions

1. A user may explicitly start one seven-calendar-day trial on this installation. It unlocks the existing Pro feature set, stores its start date in encrypted local settings, and then falls back to Starter with the monthly allowance anchored on day eight. No account, payment details, server call, or automatic charge is introduced. Existing signed keys remain the paid activation path. A user can reset the local trial by deleting app data; preventing that would require an account or server.
2. Search coverage is no longer a plan distinction. All current plans include the stable `multilingual` feature id, old signed keys gain it in memory, and old documents skipped by that gate are re-indexed once when the app next reads status. Those newly read passages count against the current allowance. Keep the old skip-reason strings so the migration can find them.
3. Common source and configuration files use the existing sandboxed plain-text parser with the existing file-size and binary checks. Desktop results are grouped as Documents, Code, and Other files. Group counts describe the top-ten returned results, not exact corpus totals; exact per-category counts would need a separate indexed query.
4. Image subject search is not shipped in this slice. The current model manifest has no image model, no image-decoding path, and no image-vector index. Adding those parts would change storage, memory, installer downloads, and privacy/security review. MobileCLIP2's published ONNX package requires a separate runtime and license compatibility review; Kairo's text embedder cannot recognize objects in a photo. Do not route images to a cloud provider or imply that images are semantically searchable until a vetted local path is implemented.

## UI

- The activation screen offers the trial before the existing licence-key form.
- The Plan section states the trial terms and Starter fallback once, without a countdown or purchase prompt.
- Language names are removed from plan rows and installer feature rows. The tokenizer and multilingual model remain unchanged.
- Search retains Kairo's existing result cap and amber exact-word highlights. Semantic-only hits keep the honest “similar meaning” label and show their supporting passage without fabricating a highlighted phrase.

## Review notes

- Model references reviewed: [Apple's MobileCLIP research repository](https://github.com/apple-aiml-research/ml-mobileclip) and its [MobileCLIP2 S0 ONNX model card](https://huggingface.co/AX1Y2JP/MobileCLIP2-S0-ONNX). Resolve the model license and ONNX Runtime compatibility before selecting it for distribution.
- The local trial is an onboarding convenience, not tamper-resistant entitlement enforcement.

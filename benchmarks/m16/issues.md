# Milestone 16 issue register

Issues are recorded without changing the frozen engine. Counts below come from explicit Dataset C labels plus target-scope cases where Balanced fidelity is below 90 or trails raw VTracer by more than 0.25 points; they are triage signals, not competitor-loss or human-preference counts.

| Category | Cases | Severity | Suspected cause | Deterministic possibility | ML relevance |
|---|---:|---|---|---|---|
| Detailed illustration (C-004, C-005, C-009, C-010, C-014, C-015, C-019, C-020…) | 10 | High on boundary cases | Texture/photo-like detail exceeds logo-focused segmentation | Out of scope unless product scope changes | Possible, but not justified by current evidence |
| Low-resolution inference (A-017-bilinear-24-to-128, A-018-bicubic-32-to-128, A-020-bilinear-24-to-128, A-021-bicubic-32-to-128, B-001, B-002, B-006, B-007…) | 18 | High in the ≤32 px bin | The frozen engine cannot recover all intended geometry from sparse or enlarged pixels | Potential deterministic continuation/primitive evidence work after independent confirmation | Possible narrow perception candidate, but competitor and human evidence are missing |
| Unsupported gradient (C-001, C-006, C-011, C-016, C-021) | 5 | High on boundary cases | VectorLab intentionally emits flat geometry | Representation feature | Low |
| Unsupported mask/filter (C-002, C-007, C-012, C-017, C-022) | 5 | High on boundary cases | Blur/filter representation is outside current scope | Representation feature or out of scope | Low |
| Variable-width stroke (C-003, C-008, C-013, C-018, C-023) | 5 | Medium | Filled calligraphic forms do not provide obvious constant-width stroke evidence | Deterministic only for obvious matched contours; otherwise out of scope | Possible narrow classification only after more evidence |

## Decision matrix

- A — Deterministic fix: investigate target-scope baseline regressions only after external/human confirmation.
- B — Representation feature: gradients and filters, if product scope expands.
- C — Learned perception candidate: none justified yet; fragmented-region continuation remains a hypothesis requiring labeled evidence.
- D — Out of scope: photo-like and heavily textured artwork under the current logo/icon focus.
- E — No action: rare changes without measurable practical impact after review.

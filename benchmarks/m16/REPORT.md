# VectorLab Milestone 16 — Automated Evaluation Report

## Status

The frozen internal evaluation is complete. The external competitive and human-preference portions are incomplete: no legitimate Vectorizer.AI SVGs were available and no human ratings were fabricated.

## Dataset

- Total: **170**; A: **75**, B: **70**, C: **25**.
- Formats: {'PNG': 139, 'JPEG': 31}.
- Apparent-resolution bins: {'33–64': 38, '≤32': 49, '65–128': 60, '129–256': 8, '>256': 15}.
- Category counts: {'A:primitive': 12, 'A:polygon': 3, 'A:compound-hole': 6, 'A:freeform': 9, 'A:symmetric': 3, 'A:mixed-logo': 3, 'A:stroke': 9, 'A:transparent': 9, 'A:compositing': 9, 'A:opaque-background': 3, 'A:low-resolution': 6, 'A:flat-logo': 3, 'B:monochrome-icon': 40, 'B:detailed-flat-illustration': 15, 'B:flat-illustration': 15, 'C:gradient': 5, 'C:shadow-blur': 5, 'C:variable-width': 5, 'C:texture': 5, 'C:photo-like': 5}.
- Exclusions: **0**.

## Output validity

- Internal SVGs: **510 valid / 0 invalid**; all were rendered with resvg and checked for embedded rasters.
- Vectorizer.AI: **0 present / 170 missing**. No substitute scores were assigned.

## Product-scope split

| Scope | Cases | Balanced mean | Max mean | VTracer mean | Balanced median nodes |
|---|---:|---:|---:|---:|---:|
| target | 115 | 94.686 | 94.781 | 91.652 | 17.0 |
| mixed-real-world | 30 | 97.190 | 97.190 | 96.851 | 127.0 |
| out-of-scope | 25 | 98.181 | 98.181 | 97.967 | 113.0 |

The target row (75 reference-backed cases plus 40 real monochrome icons) is the primary product-scope automated view. The mixed row contains Twemoji/OpenMoji flat illustrations; Dataset C is reported separately as deliberate boundary evidence.

## Automated results

| System | n | Mean fidelity | Median fidelity | A ref 1× median | A ref 4× median | A ref 16× median | Median nodes | Median shapes | Median bytes | Median ms | P75 ms | P95 ms | Max ms |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| VectorLab Balanced | 170 | 95.642 | 98.672 | 95.825 | 96.591 | 96.756 | 49.5 | 5.0 | 1920.5 | 19.943 | 121.810 | 474.636 | 743.036 |
| VectorLab Max Precision | 170 | 95.706 | 98.672 | 95.857 | 96.611 | 96.756 | 49.5 | 5.0 | 1900.0 | 29.017 | 125.290 | 564.357 | 925.756 |
| Raw VTracer | 170 | 93.498 | 98.021 | 92.954 | 93.936 | 94.226 | 92.5 | 5.0 | 3625.0 | 2.485 | 5.599 | 45.588 | 69.194 |
| Vectorizer.AI | 0 | — | — | — | — | — | — | — | — | — | — | — | — |

These are release-build local timings. Vectorizer.AI remote latency is unavailable and would not be computationally comparable.

### Median stage timings (ms)

| System | Trace | Semantic | Simplify | Appearance | Structure | Low-res | Adaptive | Eval render |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| VectorLab Balanced | 0.000 | 4.304 | 3.128 | 2.028 | 0.009 | 0.497 | — | 0.076 |
| VectorLab Max Precision | 0.000 | 4.255 | 3.076 | 1.392 | 0.008 | 0.490 | 3.340 | 0.077 |
| Raw VTracer | 0.000 | — | — | — | — | — | — | 0.084 |

## Category results

- Higher Balanced fidelity: `A:opaque-background` — n=3, mean 99.722.
- Higher Balanced fidelity: `A:flat-logo` — n=3, mean 99.502.
- Higher Balanced fidelity: `C:variable-width` — n=5, mean 99.497.
- Higher Balanced fidelity: `C:gradient` — n=5, mean 99.367.
- Higher Balanced fidelity: `A:symmetric` — n=3, mean 98.883.
- Lower Balanced fidelity: `B:monochrome-icon` — n=40, mean 88.461.
- Lower Balanced fidelity: `C:shadow-blur` — n=5, mean 95.686.
- Lower Balanced fidelity: `A:transparent` — n=9, mean 96.457.
- Lower Balanced fidelity: `B:flat-illustration` — n=15, mean 96.573.
- Lower Balanced fidelity: `A:compositing` — n=9, mean 96.641.

Full dataset/category/format/resolution tables are in `breakdowns.csv`. High native raster fidelity on boundary cases can come from dense flat-color approximation; it does not establish recovery of gradients, filters, or other unsupported semantics.

## Max Precision value

Across 170 paired cases, Max Precision improved native fidelity in **28**, tied in **142**, and worsened it in **0**. Mean gain was **0.064 points** and median gain **0.000**. Median additional wall time was **1.652 ms**. On this corpus, Max Precision did not provide a consistent aggregate quality advantage over Balanced.

## Low-resolution results

| Apparent resolution | n cases | Balanced mean | Max mean | VTracer mean |
|---|---:|---:|---:|---:|
| ≤32 | 49 | 88.571 | 88.790 | 82.869 |
| 33–64 | 38 | 98.960 | 98.965 | 98.011 |
| 65–128 | 60 | 98.222 | 98.222 | 97.756 |
| 129–256 | 8 | 99.776 | 99.776 | 97.184 |
| >256 | 15 | 97.807 | 97.807 | 97.790 |

## Editability and structure

Raw shape, node, path-command, primitive, stroke, opacity, and feature inventories are retained per output in `results.json`. Balanced used fewer median nodes and bytes than both Max Precision and raw VTracer.

| System | Expected primitive instances | Recovered same-tag proxy | Shape-count mismatch proxy | Stroke cases retained | Opacity cases retained |
|---|---:|---:|---:|---:|---:|
| VectorLab Balanced | 105 | 44 | 51 | 5/9 | 6/21 |
| VectorLab Max Precision | 105 | 44 | 51 | 5/9 | 6/21 |
| Raw VTracer | 105 | 0 | 59 | 0/9 | 0/21 |

These are transparent XML/tag and shape-count proxies, not claims of exact geometric or topological equivalence. Per-case inputs are in `reference-semantics.csv`; the evaluator also retains a topology signature. Robust mirror/rotation/spacing residual comparison and manual editability inspection remain uncompleted evidence, and are not inferred from appearance.

## Outliers

- `outliers/vectorlab-vs-vtracer-wins/`: ten largest real-world Balanced fidelity gains over raw VTracer.
- `outliers/hardest/`: ten lowest-fidelity real-world Balanced cases.
- `outliers/vectorizer-ai-wins.json`: explicitly unavailable because no competitor output exists.

## Human evaluation

**Human evaluation pending.** Seventy deterministic blind sheets show native-ish and enlarged views; `ratings-template.csv` contains the requested protocol. No preference or usability result is claimed.

## Competitive answers

1. Competitive with Vectorizer.AI: **not measurable without its production outputs and human ratings**.
2. VectorLab wins: relative to raw VTracer, the recorded paired wins and outliers show the contribution of deterministic reconstruction; they are not competitor wins.
3. Vectorizer.AI wins: **unknown**.
4. Cleaner/more editable: internal complexity is lower than VTracer, but competitor and manual editability evidence is absent.
5. Max Precision: aggregate native fidelity was slightly lower than Balanced while costing more on this corpus.
6. Low resolution: quantified above; interpretation should be category-aware.
7. Abstention: all 170 cases produced valid internal outputs; this harness cannot equate an unchanged pipeline stage with product abstention, so safe-vs-incorrect abstention is not claimed.
8. Unsupported-feature proportion: the 25 Dataset C cases are deliberate boundary probes; a competitor-relative failure proportion cannot be calculated.
9. Perceptual-interpretation proportion: not identifiable without ground truth/human or competitor evidence on Dataset B.
10. ML justification: insufficient evidence for the required competitor/human conditions.

## Decision

Potential follow-up is divided between deterministic/representation work for documented unsupported features, learned-perception candidates only for recurring target-scope ambiguity after human/competitor evidence, and out-of-scope detailed/photo-like content. No engine change was made.

ML VERDICT:
INSUFFICIENT EVIDENCE

VECTORLAB V1 ENGINE:
NOT READY — legitimate Vectorizer.AI production outputs and completed blind human ratings are missing, so target-scope competitiveness is unverified.

## Next

Acquire default automatic Vectorizer.AI SVGs for the frozen 170 IDs, ingest them without changing the manifest or engine, then complete the blind ratings and rerun this same evaluator.

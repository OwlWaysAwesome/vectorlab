#!/usr/bin/env python3
"""Generate M16 evidence summaries and visuals from the frozen evaluator output."""
from __future__ import annotations

import csv
import json
import math
import shutil
import statistics
import re
from collections import Counter, defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SYSTEMS = {"system-a": "VectorLab Balanced", "system-b": "VectorLab Max Precision", "system-c": "Raw VTracer", "system-d": "Vectorizer.AI"}


def percentile(values, p):
    values = sorted(values)
    if not values:
        return None
    position = (len(values) - 1) * p
    lo, hi = math.floor(position), math.ceil(position)
    return values[lo] if lo == hi else values[lo] * (hi - position) + values[hi] * (position - lo)


def stats(values):
    values = [float(v) for v in values if v is not None]
    if not values:
        return {k: None for k in ("n", "mean", "median", "sd", "p25", "p75", "p95", "max")}
    return {
        "n": len(values), "mean": statistics.mean(values), "median": statistics.median(values),
        "sd": statistics.stdev(values) if len(values) > 1 else 0.0, "p25": percentile(values, .25),
        "p75": percentile(values, .75), "p95": percentile(values, .95), "max": max(values),
    }


def resolution_bin(value):
    if value <= 32: return "≤32"
    if value <= 64: return "33–64"
    if value <= 128: return "65–128"
    if value <= 256: return "129–256"
    return ">256"


def fmt(value, digits=3):
    return "—" if value is None else f"{value:.{digits}f}"


def write_csv(path, rows):
    if not rows:
        return
    with path.open("w", newline="") as handle:
        writer = csv.DictWriter(handle, fieldnames=list(rows[0]))
        writer.writeheader(); writer.writerows(rows)


def svg_bar(path, title, items, maximum=None, percent=False):
    width, left, right, row_h = 960, 245, 45, 34
    height = 78 + row_h * len(items)
    vals = [max(0.0, float(v)) for _, v in items]
    maximum = maximum or max(vals or [1])
    out = [f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}">',
           '<rect width="100%" height="100%" fill="#fff"/>',
           f'<text x="24" y="34" font-family="sans-serif" font-size="20" font-weight="600">{title}</text>']
    usable = width - left - right
    for i, (label, value) in enumerate(items):
        y = 58 + i * row_h
        bar = usable * max(0.0, float(value)) / maximum
        out += [f'<text x="{left-10}" y="{y+18}" text-anchor="end" font-family="sans-serif" font-size="13">{label}</text>',
                f'<rect x="{left}" y="{y+4}" width="{usable}" height="18" fill="#eef1f4"/>',
                f'<rect x="{left}" y="{y+4}" width="{bar:.2f}" height="18" fill="#355f8a"/>',
                f'<text x="{min(left+bar+7,width-right)}" y="{y+18}" font-family="sans-serif" font-size="12">{value:.2f}{"%" if percent else ""}</text>']
    out.append('</svg>')
    path.write_text("\n".join(out))


def main():
    manifest = json.loads((ROOT / "manifest.json").read_text())
    rows = json.loads((ROOT / "results.json").read_text())
    cases = {c["id"]: c for c in manifest}
    valid = [r for r in rows if r["valid"]]
    by_key = {(r["caseId"], r["system"]): r for r in rows}
    charts = ROOT / "charts"; charts.mkdir(exist_ok=True)
    outliers = ROOT / "outliers"; outliers.mkdir(exist_ok=True)

    overall = {}
    for system in SYSTEMS:
        group = [r for r in valid if r["system"] == system]
        overall[system] = {
            "available": len(group), "rasterFidelity": stats(r["rasterFidelity"] for r in group),
            "reference1xFidelity": stats(r["reference1xFidelity"] for r in group),
            "reference4xFidelity": stats(r["reference4xFidelity"] for r in group),
            "reference16xFidelity": stats(r["reference16xFidelity"] for r in group),
            "nodes": stats(r["nodeCount"] for r in group), "shapes": stats(r["shapeCount"] for r in group),
            "svgBytes": stats(r["svgBytes"] for r in group), "processingMs": stats(r["processingMs"] for r in group),
        }
    scope = {}
    for label, accepted in (("target", {"target"}), ("mixed-real-world", {"mixed"}), ("out-of-scope", {"out-of-scope"})):
        scope[label] = {}
        ids = {c["id"] for c in manifest if c["expectedScope"] in accepted}
        for system in ("system-a", "system-b", "system-c", "system-d"):
            group = [r for r in valid if r["system"] == system and r["caseId"] in ids]
            scope[label][system] = {"n": len(group), "fidelity": stats(r["rasterFidelity"] for r in group), "nodes": stats(r["nodeCount"] for r in group)}

    paired = []
    for case_id in cases:
        a, b, c = (by_key[(case_id, s)] for s in ("system-a", "system-b", "system-c"))
        paired.append({"caseId": case_id, "dataset": cases[case_id]["dataset"], "balancedToMax": b["rasterFidelity"] - a["rasterFidelity"],
                       "balancedVsVtracer": a["rasterFidelity"] - c["rasterFidelity"], "maxVsVtracer": b["rasterFidelity"] - c["rasterFidelity"],
                       "extraMs": b["processingMs"] - a["processingMs"]})
    gains = [x["balancedToMax"] for x in paired]
    eps = 1e-9
    mode = {"improved": sum(x > eps for x in gains), "tied": sum(abs(x) <= eps for x in gains), "worsened": sum(x < -eps for x in gains),
            "gain": stats(gains), "additionalMs": stats(x["extraMs"] for x in paired)}

    breakdown_rows = []
    for dimension, getter in (("dataset", lambda c: c["dataset"]), ("category", lambda c: f'{c["dataset"]}:{c["category"]}'),
                              ("resolution", lambda c: resolution_bin(c["apparentResolution"])),
                              ("format", lambda c: "JPEG" if c["sourceType"] in ("jpg", "jpeg") else c["sourceType"].upper())):
        groups = defaultdict(list)
        for row in valid:
            groups[(getter(cases[row["caseId"]]), row["system"])].append(row)
        for (bucket, system), group in sorted(groups.items()):
            breakdown_rows.append({"dimension": dimension, "bucket": bucket, "system": system, "n": len(group),
                                   "mean_fidelity": stats(r["rasterFidelity"] for r in group)["mean"],
                                   "median_fidelity": stats(r["rasterFidelity"] for r in group)["median"],
                                   "median_nodes": stats(r["nodeCount"] for r in group)["median"],
                                   "median_svg_bytes": stats(r["svgBytes"] for r in group)["median"],
                                   "median_processing_ms": stats(r["processingMs"] for r in group)["median"]})
    write_csv(ROOT / "breakdowns.csv", breakdown_rows)
    write_csv(ROOT / "mode-comparison.csv", paired)

    semantic_rows = []
    primitive_tags = ("circle", "ellipse", "rect", "line", "polygon", "polyline")
    for case in (c for c in manifest if c["dataset"] == "A"):
        ref_path = Path(case["referenceSvg"])
        if not ref_path.is_absolute():
            ref_path = (ROOT.parent.parent / ref_path).resolve()
        source = ref_path.read_text()
        expected = {tag: len(re.findall(fr"<{tag}(?:\s|>)", source)) for tag in primitive_tags}
        expected_shapes = sum(expected.values()) + len(re.findall(r"<path(?:\s|>)", source))
        expected_stroke = bool(re.search(r"\bstroke\s*=", source))
        expected_opacity = bool(re.search(r"\b(?:opacity|fill-opacity|stroke-opacity)\s*=", source))
        for system in ("system-a", "system-b", "system-c"):
            row = by_key[(case["id"], system)]; inventory = row["featureInventory"]
            recovered = sum(min(expected[tag], inventory.get(tag, 0)) for tag in primitive_tags)
            candidate_primitives = sum(inventory.get(tag, 0) for tag in primitive_tags)
            semantic_rows.append({"case_id": case["id"], "system": system, "expected_shapes_proxy": expected_shapes,
                                  "candidate_shapes": row["shapeCount"], "expected_primitives": sum(expected.values()),
                                  "correctly_recovered_primitives_proxy": recovered, "false_primitive_excess_proxy": max(0, candidate_primitives-recovered),
                                  "generic_paths": inventory.get("path", 0), "shape_count_mismatch_proxy": row["shapeCount"] != expected_shapes,
                                  "expected_stroke": expected_stroke, "actual_stroke": inventory.get("stroke", 0) > 0,
                                  "expected_opacity": expected_opacity, "actual_opacity": inventory.get("opacity", 0) > 0})
    write_csv(ROOT / "reference-semantics.csv", semantic_rows)

    # A transparent rule-based issue taxonomy; this is not a human or competitor judgment.
    taxonomy = defaultdict(list)
    category_map = {"stroke": "Stroke inference", "low-resolution": "Low-resolution inference", "compositing": "Transparency/compositing",
                    "transparent": "Transparency/compositing", "opaque-background": "Opaque-background inference", "primitive": "Primitive inference",
                    "symmetric": "Structural inference", "freeform": "Freeform geometry", "compound-hole": "Segmentation / region interpretation"}
    for item in paired:
        case = cases[item["caseId"]]
        if case["dataset"] == "C":
            key = {"gradient": "Unsupported gradient", "shadow-blur": "Unsupported mask/filter", "variable-width": "Variable-width stroke",
                   "texture": "Detailed illustration", "photo-like": "Detailed illustration"}[case["category"]]
            taxonomy[key].append(case["id"])
        elif case["expectedScope"] == "target" and (item["balancedVsVtracer"] < -0.25 or by_key[(case["id"], "system-a")]["rasterFidelity"] < 90):
            if case["apparentResolution"] <= 32: key = "Low-resolution inference"
            elif case["dataset"] == "B" and case["category"] != "monochrome-icon": key = "Detailed illustration"
            else: key = category_map.get(case["category"], "Segmentation / region interpretation")
            taxonomy[key].append(case["id"])
    taxonomy_json = {key: {"count": len(ids), "cases": ids} for key, ids in sorted(taxonomy.items())}

    # B-only outliers have blind visual sheets.
    b_pairs = [x for x in paired if x["dataset"] == "B"]
    top_wins = sorted(b_pairs, key=lambda x: x["balancedVsVtracer"], reverse=True)[:10]
    hardest = sorted(b_pairs, key=lambda x: by_key[(x["caseId"], "system-a")]["rasterFidelity"])[:10]
    for label, selected in (("vectorlab-vs-vtracer-wins", top_wins), ("hardest", hardest)):
        target = outliers / label; target.mkdir(exist_ok=True)
        for item in selected:
            source = ROOT / "contact-sheets" / f'{item["caseId"]}.png'
            if source.exists(): shutil.copy2(source, target / source.name)
        (target / "index.json").write_text(json.dumps(selected, indent=2))
    (outliers / "vectorizer-ai-wins.json").write_text(json.dumps({"status": "unavailable", "reason": "0 Vectorizer.AI outputs were supplied"}, indent=2))

    summary = {"datasetCounts": Counter(c["dataset"] for c in manifest), "formatCounts": Counter("JPEG" if c["sourceType"] in ("jpg", "jpeg") else c["sourceType"].upper() for c in manifest),
               "resolutionCounts": Counter(resolution_bin(c["apparentResolution"]) for c in manifest), "categoryCounts": Counter(f'{c["dataset"]}:{c["category"]}' for c in manifest),
               "validInternalOutputs": sum(r["available"] and r["valid"] and r["system"] != "system-d" for r in rows),
               "invalidInternalOutputs": sum(r["available"] and not r["valid"] and r["system"] != "system-d" for r in rows),
               "missingVectorizerAi": sum(r["system"] == "system-d" and not r["available"] for r in rows),
               "overall": overall, "scope": scope, "modeComparison": mode, "failureTaxonomy": taxonomy_json,
               "referenceSemantics": {s: {"expectedPrimitives": sum(x["expected_primitives"] for x in semantic_rows if x["system"] == s),
                                            "recoveredPrimitiveProxy": sum(x["correctly_recovered_primitives_proxy"] for x in semantic_rows if x["system"] == s),
                                            "shapeMismatchProxyCases": sum(x["shape_count_mismatch_proxy"] for x in semantic_rows if x["system"] == s),
                                            "expectedStrokeCases": sum(x["expected_stroke"] for x in semantic_rows if x["system"] == s),
                                            "actualStrokeCases": sum(x["expected_stroke"] and x["actual_stroke"] for x in semantic_rows if x["system"] == s),
                                            "expectedOpacityCases": sum(x["expected_opacity"] for x in semantic_rows if x["system"] == s),
                                            "actualOpacityCases": sum(x["expected_opacity"] and x["actual_opacity"] for x in semantic_rows if x["system"] == s)} for s in ("system-a","system-b","system-c")},
               "topVectorLabVsVTracerWins": top_wins, "hardestRealWorld": hardest}
    (ROOT / "summary.json").write_text(json.dumps(summary, indent=2))

    svg_bar(charts / "fidelity-by-system.svg", "Native-size Raster Fidelity (all cases)", [(SYSTEMS[s], overall[s]["rasterFidelity"]["mean"]) for s in ("system-a", "system-b", "system-c")], 100, True)
    svg_bar(charts / "node-complexity.svg", "Median node count (all cases)", [(SYSTEMS[s], overall[s]["nodes"]["median"]) for s in ("system-a", "system-b", "system-c")])
    svg_bar(charts / "processing-time.svg", "Median local processing time (ms)", [(SYSTEMS[s], overall[s]["processingMs"]["median"]) for s in ("system-a", "system-b", "system-c")])
    svg_bar(charts / "max-gain-distribution.svg", "Max Precision paired outcomes", [("Improved", mode["improved"]), ("Tied", mode["tied"]), ("Worsened", mode["worsened"])])
    svg_bar(charts / "failure-taxonomy.svg", "Rule-based issue taxonomy (case count)", [(k, v["count"]) for k, v in taxonomy_json.items()])
    res_items = []
    for bucket in ("≤32", "33–64", "65–128", "129–256", ">256"):
        group = [by_key[(c["id"], "system-a")]["rasterFidelity"] for c in manifest if resolution_bin(c["apparentResolution"]) == bucket]
        res_items.append((bucket, statistics.mean(group)))
    svg_bar(charts / "quality-by-resolution.svg", "Balanced mean fidelity by apparent resolution", res_items, 100, True)
    category_items = []
    for category in sorted(set(c["category"] for c in manifest)):
        group = [by_key[(c["id"], "system-a")]["rasterFidelity"] for c in manifest if c["category"] == category]
        category_items.append((category, statistics.mean(group)))
    svg_bar(charts / "fidelity-by-category.svg", "Balanced mean fidelity by category", category_items, 100, True)
    svg_bar(charts / "win-tie-loss.svg", "Balanced vs raw VTracer paired fidelity", [("Win", sum(x["balancedVsVtracer"] > eps for x in paired)), ("Tie", sum(abs(x["balancedVsVtracer"]) <= eps for x in paired)), ("Loss", sum(x["balancedVsVtracer"] < -eps for x in paired))])
    pareto = sorted(((overall[s]["nodes"]["median"], overall[s]["rasterFidelity"]["mean"], SYSTEMS[s]) for s in ("system-a", "system-b", "system-c")))
    (charts / "fidelity-vs-complexity.svg").write_text(scatter_svg("Mean fidelity vs median node count", pareto))

    write_report(manifest, rows, summary, breakdown_rows, by_key)
    write_issues(taxonomy_json)


def scatter_svg(title, points):
    width, height, left, top, right, bottom = 800, 520, 80, 60, 40, 70
    max_x = max(x for x, _, _ in points) * 1.1
    out = [f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}"><rect width="100%" height="100%" fill="white"/>',
           f'<text x="24" y="32" font-family="sans-serif" font-size="20" font-weight="600">{title}</text>',
           f'<line x1="{left}" y1="{height-bottom}" x2="{width-right}" y2="{height-bottom}" stroke="#333"/>', f'<line x1="{left}" y1="{top}" x2="{left}" y2="{height-bottom}" stroke="#333"/>',
           f'<text x="{width/2}" y="{height-20}" text-anchor="middle" font-family="sans-serif" font-size="13">Median nodes (axis begins at 0)</text>']
    for x, y, label in points:
        px = left + x / max_x * (width-left-right); py = top + (100-y) / 100 * (height-top-bottom)
        out += [f'<circle cx="{px:.1f}" cy="{py:.1f}" r="7" fill="#355f8a"/>', f'<text x="{px+10:.1f}" y="{py-8:.1f}" font-family="sans-serif" font-size="12">{label}: {y:.2f}</text>']
    out.append('</svg>'); return "\n".join(out)


def write_report(manifest, rows, summary, breakdown, by_key):
    o, mode = summary["overall"], summary["modeComparison"]
    lines = ["# VectorLab Milestone 16 — Automated Evaluation Report", "", "## Status", "",
             "The frozen internal evaluation is complete. The external competitive and human-preference portions are incomplete: no legitimate Vectorizer.AI SVGs were available and no human ratings were fabricated.", "",
             "## Dataset", "", f"- Total: **{len(manifest)}**; A: **75**, B: **70**, C: **25**.",
             f"- Formats: {dict(summary['formatCounts'])}.", f"- Apparent-resolution bins: {dict(summary['resolutionCounts'])}.",
             f"- Category counts: {dict(summary['categoryCounts'])}.", "- Exclusions: **0**.", "",
             "## Output validity", "", f"- Internal SVGs: **{summary['validInternalOutputs']} valid / {summary['invalidInternalOutputs']} invalid**; all were rendered with resvg and checked for embedded rasters.",
             f"- Vectorizer.AI: **0 present / {summary['missingVectorizerAi']} missing**. No substitute scores were assigned.", "",
             "## Product-scope split", "", "| Scope | Cases | Balanced mean | Max mean | VTracer mean | Balanced median nodes |", "|---|---:|---:|---:|---:|---:|"]
    for label in ("target", "mixed-real-world", "out-of-scope"):
        x=summary["scope"][label]
        lines.append(f"| {label} | {x['system-a']['n']} | {fmt(x['system-a']['fidelity']['mean'])} | {fmt(x['system-b']['fidelity']['mean'])} | {fmt(x['system-c']['fidelity']['mean'])} | {fmt(x['system-a']['nodes']['median'],1)} |")
    lines += ["", "The target row (75 reference-backed cases plus 40 real monochrome icons) is the primary product-scope automated view. The mixed row contains Twemoji/OpenMoji flat illustrations; Dataset C is reported separately as deliberate boundary evidence.", "",
             "## Automated results", "", "| System | n | Mean fidelity | Median fidelity | A ref 1× median | A ref 4× median | A ref 16× median | Median nodes | Median shapes | Median bytes | Median ms | P75 ms | P95 ms | Max ms |", "|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|"]
    for s in ("system-a", "system-b", "system-c", "system-d"):
        x=o[s]; lines.append(f"| {SYSTEMS[s]} | {x['available']} | {fmt(x['rasterFidelity']['mean'])} | {fmt(x['rasterFidelity']['median'])} | {fmt(x['reference1xFidelity']['median'])} | {fmt(x['reference4xFidelity']['median'])} | {fmt(x['reference16xFidelity']['median'])} | {fmt(x['nodes']['median'],1)} | {fmt(x['shapes']['median'],1)} | {fmt(x['svgBytes']['median'],1)} | {fmt(x['processingMs']['median'])} | {fmt(x['processingMs']['p75'])} | {fmt(x['processingMs']['p95'])} | {fmt(x['processingMs']['max'])} |")
    stage_rows=[]
    for system in ("system-a","system-b","system-c"):
        group=[r for r in rows if r["system"]==system and r["valid"]]
        stage_rows.append((SYSTEMS[system],)+tuple(statistics.median([r[k] for r in group if r[k] is not None]) if any(r[k] is not None for r in group) else None for k in ("tracingMs","semanticMs","simplificationMs","appearanceMs","structuralMs","lowResolutionMs","adaptiveRefinementMs","evaluationRenderMs")))
    lines += ["", "These are release-build local timings. Vectorizer.AI remote latency is unavailable and would not be computationally comparable.", "", "### Median stage timings (ms)", "", "| System | Trace | Semantic | Simplify | Appearance | Structure | Low-res | Adaptive | Eval render |", "|---|---:|---:|---:|---:|---:|---:|---:|---:|"]
    for row in stage_rows: lines.append("| "+" | ".join([row[0]]+[fmt(x) for x in row[1:]])+" |")
    lines += ["", "## Category results", ""]
    category_balanced=[r for r in breakdown if r["dimension"]=="category" and r["system"]=="system-a"]
    for item in sorted(category_balanced,key=lambda x:x["mean_fidelity"],reverse=True)[:5]: lines.append(f"- Higher Balanced fidelity: `{item['bucket']}` — n={item['n']}, mean {item['mean_fidelity']:.3f}.")
    for item in sorted(category_balanced,key=lambda x:x["mean_fidelity"])[:5]: lines.append(f"- Lower Balanced fidelity: `{item['bucket']}` — n={item['n']}, mean {item['mean_fidelity']:.3f}.")
    lines += ["", "Full dataset/category/format/resolution tables are in `breakdowns.csv`. High native raster fidelity on boundary cases can come from dense flat-color approximation; it does not establish recovery of gradients, filters, or other unsupported semantics.", "", "## Max Precision value", "",
              f"Across 170 paired cases, Max Precision improved native fidelity in **{mode['improved']}**, tied in **{mode['tied']}**, and worsened it in **{mode['worsened']}**. Mean gain was **{mode['gain']['mean']:.3f} points** and median gain **{mode['gain']['median']:.3f}**. Median additional wall time was **{mode['additionalMs']['median']:.3f} ms**. On this corpus, Max Precision did not provide a consistent aggregate quality advantage over Balanced.", "",
              "## Low-resolution results", "", "| Apparent resolution | n cases | Balanced mean | Max mean | VTracer mean |", "|---|---:|---:|---:|---:|"]
    for bucket in ("≤32", "33–64", "65–128", "129–256", ">256"):
        vals=[]
        for system in ("system-a","system-b","system-c"):
            group=[r["mean_fidelity"] for r in breakdown if r["dimension"]=="resolution" and r["bucket"]==bucket and r["system"]==system]
            vals.append(group[0] if group else None)
        n=sum(1 for c in manifest if resolution_bin(c["apparentResolution"])==bucket)
        lines.append(f"| {bucket} | {n} | {fmt(vals[0])} | {fmt(vals[1])} | {fmt(vals[2])} |")
    sem=summary["referenceSemantics"]
    lines += ["", "## Editability and structure", "", "Raw shape, node, path-command, primitive, stroke, opacity, and feature inventories are retained per output in `results.json`. Balanced used fewer median nodes and bytes than both Max Precision and raw VTracer.", "", "| System | Expected primitive instances | Recovered same-tag proxy | Shape-count mismatch proxy | Stroke cases retained | Opacity cases retained |", "|---|---:|---:|---:|---:|---:|"]
    for s in ("system-a","system-b","system-c"):
        x=sem[s]; lines.append(f"| {SYSTEMS[s]} | {x['expectedPrimitives']} | {x['recoveredPrimitiveProxy']} | {x['shapeMismatchProxyCases']} | {x['actualStrokeCases']}/{x['expectedStrokeCases']} | {x['actualOpacityCases']}/{x['expectedOpacityCases']} |")
    lines += ["", "These are transparent XML/tag and shape-count proxies, not claims of exact geometric or topological equivalence. Per-case inputs are in `reference-semantics.csv`; the evaluator also retains a topology signature. Robust mirror/rotation/spacing residual comparison and manual editability inspection remain uncompleted evidence, and are not inferred from appearance.", "",
              "## Outliers", "", "- `outliers/vectorlab-vs-vtracer-wins/`: ten largest real-world Balanced fidelity gains over raw VTracer.", "- `outliers/hardest/`: ten lowest-fidelity real-world Balanced cases.", "- `outliers/vectorizer-ai-wins.json`: explicitly unavailable because no competitor output exists.", "",
              "## Human evaluation", "", "**Human evaluation pending.** Seventy deterministic blind sheets show native-ish and enlarged views; `ratings-template.csv` contains the requested protocol. No preference or usability result is claimed.", "",
              "## Competitive answers", "", "1. Competitive with Vectorizer.AI: **not measurable without its production outputs and human ratings**.", "2. VectorLab wins: relative to raw VTracer, the recorded paired wins and outliers show the contribution of deterministic reconstruction; they are not competitor wins.", "3. Vectorizer.AI wins: **unknown**.", "4. Cleaner/more editable: internal complexity is lower than VTracer, but competitor and manual editability evidence is absent.", "5. Max Precision: aggregate native fidelity was slightly lower than Balanced while costing more on this corpus.", "6. Low resolution: quantified above; interpretation should be category-aware.", "7. Abstention: all 170 cases produced valid internal outputs; this harness cannot equate an unchanged pipeline stage with product abstention, so safe-vs-incorrect abstention is not claimed.", "8. Unsupported-feature proportion: the 25 Dataset C cases are deliberate boundary probes; a competitor-relative failure proportion cannot be calculated.", "9. Perceptual-interpretation proportion: not identifiable without ground truth/human or competitor evidence on Dataset B.", "10. ML justification: insufficient evidence for the required competitor/human conditions.", "",
              "## Decision", "", "Potential follow-up is divided between deterministic/representation work for documented unsupported features, learned-perception candidates only for recurring target-scope ambiguity after human/competitor evidence, and out-of-scope detailed/photo-like content. No engine change was made.", "",
              "ML VERDICT:", "INSUFFICIENT EVIDENCE", "", "VECTORLAB V1 ENGINE:", "NOT READY — legitimate Vectorizer.AI production outputs and completed blind human ratings are missing, so target-scope competitiveness is unverified.", "", "## Next", "", "Acquire default automatic Vectorizer.AI SVGs for the frozen 170 IDs, ingest them without changing the manifest or engine, then complete the blind ratings and rerun this same evaluator."]
    (ROOT / "REPORT.md").write_text("\n".join(lines) + "\n")


def write_issues(taxonomy):
    notes = {"Unsupported gradient": ("High on boundary cases", "VectorLab intentionally emits flat geometry", "Representation feature", "Low"),
             "Unsupported mask/filter": ("High on boundary cases", "Blur/filter representation is outside current scope", "Representation feature or out of scope", "Low"),
             "Variable-width stroke": ("Medium", "Filled calligraphic forms do not provide obvious constant-width stroke evidence", "Deterministic only for obvious matched contours; otherwise out of scope", "Possible narrow classification only after more evidence"),
             "Detailed illustration": ("High on boundary cases", "Texture/photo-like detail exceeds logo-focused segmentation", "Out of scope unless product scope changes", "Possible, but not justified by current evidence"),
             "Low-resolution inference": ("High in the ≤32 px bin", "The frozen engine cannot recover all intended geometry from sparse or enlarged pixels", "Potential deterministic continuation/primitive evidence work after independent confirmation", "Possible narrow perception candidate, but competitor and human evidence are missing")}
    lines=["# Milestone 16 issue register", "", "Issues are recorded without changing the frozen engine. Counts below come from explicit Dataset C labels plus target-scope cases where Balanced fidelity is below 90 or trails raw VTracer by more than 0.25 points; they are triage signals, not competitor-loss or human-preference counts.", "", "| Category | Cases | Severity | Suspected cause | Deterministic possibility | ML relevance |", "|---|---:|---|---|---|---|"]
    for key, value in taxonomy.items():
        severity,cause,det,ml=notes.get(key,("Medium", "Category-specific reconstruction changed a baseline that already matched the raster", "Review after M16; do not tune from this benchmark alone", "Unknown pending competitor and human evidence"))
        preview=", ".join(value["cases"][:8]) + ("…" if value["count"]>8 else "")
        lines.append(f"| {key} ({preview}) | {value['count']} | {severity} | {cause} | {det} | {ml} |")
    lines += ["", "## Decision matrix", "", "- A — Deterministic fix: investigate target-scope baseline regressions only after external/human confirmation.", "- B — Representation feature: gradients and filters, if product scope expands.", "- C — Learned perception candidate: none justified yet; fragmented-region continuation remains a hypothesis requiring labeled evidence.", "- D — Out of scope: photo-like and heavily textured artwork under the current logo/icon focus.", "- E — No action: rare changes without measurable practical impact after review."]
    (ROOT / "issues.md").write_text("\n".join(lines)+"\n")


if __name__ == "__main__": main()

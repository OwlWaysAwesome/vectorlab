#!/usr/bin/env python3
"""Milestone 18 before/after analysis comparing M17 baseline and M18 final."""
import base64, csv, hashlib, json, math, re, statistics
from collections import Counter, defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parent
M16 = ROOT.parent / 'm16'
MAN = json.loads((M16 / 'manifest.json').read_text())
CASES = {x['id']: x for x in MAN}
BEFORE = json.loads((ROOT / 'baseline/results.json').read_text())
AFTER = json.loads((ROOT / 'final/results.json').read_text())
SYSTEMS = ('system-a', 'system-b', 'system-c')

def pct(v, p):
    v = sorted(v)
    x = (len(v) - 1) * p
    a = math.floor(x)
    b = math.ceil(x)
    return v[a] if a == b else v[a] * (b - x) + v[b] * (x - a)

def metrics(rows, system):
    q = [x for x in rows if x['system'] == system and x['valid']]
    t = [x['processingMs'] for x in q]
    target = [x for x in q if CASES[x['caseId']]['expectedScope'] == 'target']
    low = [x for x in q if CASES[x['caseId']]['apparentResolution'] <= 32]
    return {
        'n': len(q),
        'mean': statistics.mean(x['rasterFidelity'] for x in q),
        'targetMean': statistics.mean(x['rasterFidelity'] for x in target),
        'ref16Median': statistics.median(x['reference16xFidelity'] for x in q if x['dataset'] == 'A'),
        'lowMean': statistics.mean(x['rasterFidelity'] for x in low),
        'nodesMedian': statistics.median(x['nodeCount'] for x in q),
        'shapesMedian': statistics.median(x['shapeCount'] for x in q),
        'bytesMedian': statistics.median(x['svgBytes'] for x in q),
        'timeMedian': statistics.median(t),
        'timeP75': pct(t, .75),
        'timeP95': pct(t, .95),
        'timeMax': max(t)
    }

def index(rows):
    return {(x['caseId'], x['system']): x for x in rows}

def write_csv(path, rows):
    if not rows:
        return
    with path.open('w', newline='') as f:
        w = csv.DictWriter(f, fieldnames=list(rows[0]))
        w.writeheader()
        w.writerows(rows)

def regression_taxonomy(bi, ai):
    out = []
    for c in MAN:
        a = ai[(c['id'], 'system-a')]
        b = ai[(c['id'], 'system-b')]
        d = b['rasterFidelity'] - a['rasterFidelity']
        if d >= -1e-9:
            continue
        if c['apparentResolution'] <= 32:
            reason = 'Max low-resolution policy differs'
        elif b['featureInventory'].get('stroke') != a['featureInventory'].get('stroke') or b['featureInventory'].get('opacity') != a['featureInventory'].get('opacity'):
            reason = 'Appearance reconstruction differs'
        elif b['primitiveCount'] != a['primitiveCount']:
            reason = 'Max semantic candidate differs'
        elif b['shapeCount'] != a['shapeCount']:
            reason = 'Pretrace/structural candidate differs'
        elif b['nodeCount'] > a['nodeCount']:
            reason = 'Max retains excessive trace detail / conservative simplification'
        elif b.get('adaptiveRefinementMs') is not None:
            reason = 'Adaptive refinement cannot recover upstream difference'
        else:
            reason = 'Unknown'
        out.append({
            'case_id': c['id'],
            'category': c['category'],
            'first_divergence_stage': 'tracing/pretrace (configuration-level attribution)',
            'fidelity_delta': d,
            'node_delta': b['nodeCount'] - a['nodeCount'],
            'shape_delta': b['shapeCount'] - a['shapeCount'],
            'bytes_delta': b['svgBytes'] - a['svgBytes'],
            'cause': reason
        })
    return out

def lowres_review(ai):
    rows = []
    for c in MAN:
        if c['apparentResolution'] > 32:
            continue
        r = ai[(c['id'], 'system-a')]
        svg_path = ROOT / 'final/outputs/system-a' / f"{c['id']}.svg"
        svg = svg_path.read_text() if svg_path.exists() else ""
        f = r['rasterFidelity']
        if f >= 95:
            kind = 'Output perceptually plausible / metric acceptable'
        elif re.search(r'fill="#(?:950095|ff00ff)"', svg, re.I):
            kind = 'Paint problem: transparency sentinel contamination'
        elif c['category'] in ('compositing', 'transparent'):
            kind = 'Paint/transparency problem'
        elif c['category'] == 'stroke':
            kind = 'Stroke recovery missed or AA/coverage issue'
        elif c['category'] in ('primitive', 'polygon'):
            kind = 'Primitive recovery missed or AA/coverage issue'
        elif c['category'] in ('freeform', 'low-resolution', 'compound-hole'):
            kind = 'Freeform/topology recovery missed'
        elif r['shapeCount'] <= 2 and f < 85:
            kind = 'Incorrect segmentation / region interpretation'
        else:
            kind = 'AA/coverage issue'
        rows.append({
            'case_id': c['id'],
            'dataset': c['dataset'],
            'category': c['category'],
            'apparent_resolution': c['apparentResolution'],
            'fidelity': f,
            'nodes': r['nodeCount'],
            'shapes': r['shapeCount'],
            'classification': kind
        })
    return rows

def performance(rows, system, label):
    keys = ('semanticMs', 'simplificationMs', 'appearanceMs', 'structuralMs', 'lowResolutionMs', 'adaptiveRefinementMs')
    out = []
    for r in sorted((x for x in rows if x['system'] == system and x['valid']), key=lambda x: x['processingMs'], reverse=True)[:20]:
        values = {k: (r.get(k) or 0) for k in keys}
        dominant = max(values, key=values.get) if any(values.values()) else 'tracing'
        out.append({
            'snapshot': label,
            'system': system,
            'case_id': r['caseId'],
            'processing_ms': r['processingMs'],
            'nodes': r['nodeCount'],
            'shapes': r['shapeCount'],
            'pixels': CASES[r['caseId']]['width'] * CASES[r['caseId']]['height'],
            'dominant_recorded_stage': dominant,
            'dominant_stage_ms': values.get(dominant, 0)
        })
    return out

def generate_reference_semantics(ai):
    semantic_rows = []
    primitive_tags = ("circle", "ellipse", "rect", "line", "polygon", "polyline")
    for case in (c for c in MAN if c["dataset"] == "A"):
        source = Path(case["referenceSvg"]).read_text()
        expected = {tag: len(re.findall(fr"<{tag}(?:\s|>)", source)) for tag in primitive_tags}
        expected_shapes = sum(expected.values()) + len(re.findall(r"<path(?:\s|>)", source))
        expected_stroke = bool(re.search(r"\bstroke\s*=", source))
        expected_opacity = bool(re.search(r"\b(?:opacity|fill-opacity|stroke-opacity)\s*=", source))
        for system in ("system-a", "system-b", "system-c"):
            row = ai[(case["id"], system)]
            inventory = row.get("featureInventory", {})
            recovered = sum(min(expected[tag], inventory.get(tag, 0)) for tag in primitive_tags)
            candidate_primitives = sum(inventory.get(tag, 0) for tag in primitive_tags)
            semantic_rows.append({
                "case_id": case["id"],
                "system": system,
                "expected_shapes_proxy": expected_shapes,
                "candidate_shapes": row["shapeCount"],
                "expected_primitives": sum(expected.values()),
                "correctly_recovered_primitives_proxy": recovered,
                "false_primitive_excess_proxy": max(0, candidate_primitives - recovered),
                "generic_paths": inventory.get("path", 0),
                "shape_count_mismatch_proxy": row["shapeCount"] != expected_shapes,
                "expected_stroke": expected_stroke,
                "actual_stroke": inventory.get("stroke", 0) > 0,
                "expected_opacity": expected_opacity,
                "actual_opacity": inventory.get("opacity", 0) > 0
            })
    write_csv(ROOT / "final/reference-semantics.csv", semantic_rows)
    return semantic_rows

def main():
    bi = index(BEFORE)
    ai = index(AFTER)
    ROOT.joinpath('outliers').mkdir(exist_ok=True)
    reg = regression_taxonomy(bi, ai)
    low = lowres_review(ai)
    perf = (performance(BEFORE, 'system-a', 'before') + performance(BEFORE, 'system-b', 'before') +
            performance(AFTER, 'system-a', 'after') + performance(AFTER, 'system-b', 'after'))
    
    write_csv(ROOT / 'max-regression-taxonomy.csv', reg)
    write_csv(ROOT / 'lowres-review.csv', low)
    write_csv(ROOT / 'performance-outliers.csv', perf)
    generate_reference_semantics(ai)
    
    before_pair = [(c['id'], bi[(c['id'], 'system-b')]['rasterFidelity'] - bi[(c['id'], 'system-a')]['rasterFidelity']) for c in MAN]
    after_pair = [(c['id'], ai[(c['id'], 'system-b')]['rasterFidelity'] - ai[(c['id'], 'system-a')]['rasterFidelity']) for c in MAN]
    
    bmet = {s: metrics(BEFORE, s) for s in SYSTEMS}
    amet = {s: metrics(AFTER, s) for s in SYSTEMS}
    bd = [d for _, d in before_pair]
    ad = [d for _, d in after_pair]
    
    summary = {
        'before': bmet,
        'after': amet,
        'maxBefore': {
            'wins': sum(x > 1e-9 for x in bd),
            'ties': sum(abs(x) <= 1e-9 for x in bd),
            'losses': sum(x < -1e-9 for x in bd),
            'meanDelta': statistics.mean(bd),
            'medianDelta': statistics.median(bd)
        },
        'maxAfter': {
            'wins': sum(x > 1e-9 for x in ad),
            'ties': sum(abs(x) <= 1e-9 for x in ad),
            'losses': sum(x < -1e-9 for x in ad),
            'meanDelta': statistics.mean(ad),
            'medianDelta': statistics.median(ad)
        },
        'maxRegressionTaxonomy': Counter(x['cause'] for x in reg),
        'lowResolutionTaxonomy': Counter(x['classification'] for x in low),
        'validFinalOutputs': sum(x['valid'] and x['system'] != 'system-d' for x in AFTER),
        'b036_before': bi.get(('B-036', 'system-a')),
        'b036_after': ai.get(('B-036', 'system-a'))
    }
    (ROOT / 'summary.json').write_text(json.dumps(summary, indent=2))
    print("M18 Analysis Completed successfully.")
    print("Summary:")
    print(json.dumps({
        'Balanced_before_target': bmet['system-a']['targetMean'],
        'Balanced_after_target': amet['system-a']['targetMean'],
        'Balanced_before_all': bmet['system-a']['mean'],
        'Balanced_after_all': amet['system-a']['mean'],
        'Balanced_before_ref16': bmet['system-a']['ref16Median'],
        'Balanced_after_ref16': amet['system-a']['ref16Median'],
        'Balanced_before_low32': bmet['system-a']['lowMean'],
        'Balanced_after_low32': amet['system-a']['lowMean'],
        'Max_wins_ties_losses': (summary['maxAfter']['wins'], summary['maxAfter']['ties'], summary['maxAfter']['losses']),
        'valid_svgs': summary['validFinalOutputs'],
        'lowres_taxonomy': summary['lowResolutionTaxonomy']
    }, indent=2))

if __name__ == '__main__':
    main()

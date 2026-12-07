"""Cross-engine benchmark and human-review report builder.

Aggregates repeatable per-engine evaluation runs into machine-readable JSON,
Markdown, and offline self-contained HTML reports with multi-view renders.
Failures and unreviewed cases remain explicitly visible.
"""
from __future__ import annotations

from html import escape
import json
import math
from pathlib import Path
import statistics
from typing import Any

from .render import DEFAULT_CAMERA, load_mesh, render
from .report import data_image

HUMAN_REVIEW_DIMENSIONS = (
    'shapeFidelity',
    'viewConsistency',
    'unseenSurfacePlausibility',
    'thinFeaturePreservation',
    'textureFidelity',
    'downstreamEditingEase',
    'overallUsefulness',
)


def percentile(values: list[float], pct: float) -> float | None:
    """Compute linear-interpolated percentile (0..100) for non-empty numeric lists."""
    if not values:
        return None
    ordered = sorted(float(v) for v in values)
    if len(ordered) == 1:
        return ordered[0]
    rank = (len(ordered) - 1) * (pct / 100.0)
    low = math.floor(rank)
    high = math.ceil(rank)
    if low == high:
        return ordered[low]
    weight = rank - low
    return ordered[low] * (1.0 - weight) + ordered[high] * weight


def _median_or_none(values: list[float | int]) -> float | None:
    return float(statistics.median(values)) if values else None


def _load_reviews(reviews_path: Path | None) -> dict[str, dict[str, Any]]:
    if reviews_path is None:
        return {}
    payload = json.loads(Path(reviews_path).read_text(encoding='utf-8'))
    rows = payload.get('cases', payload) if isinstance(payload, dict) else payload
    if isinstance(rows, dict):
        return {str(k): dict(v) for k, v in rows.items() if isinstance(v, dict)}
    if isinstance(rows, list):
        return {str(row['id']): dict(row) for row in rows if isinstance(row, dict) and 'id' in row}
    return {}


def summarize_engine_run(
    run_path: Path,
    reviews: dict[str, dict[str, Any]] | None = None,
    render_multiview: bool = False,
) -> dict[str, Any]:
    """Summarize one evaluation/benchmark run directory into structured metrics."""
    run_path = Path(run_path).resolve()
    data = json.loads((run_path / 'report.json').read_text(encoding='utf-8'))
    results = data.get('results') or []
    reviews = reviews or {}

    latencies: list[float] = []
    rss_values: list[float] = []
    vram_values: list[float] = []
    faces: list[int] = []
    vertices: list[int] = []
    components: list[int] = []
    degenerate_total = 0
    watertight_count = 0
    missing_material_count = 0
    export_reimport_ok = 0
    texture_resolutions: dict[str, int] = {}

    succeeded = 0
    failed = 0
    cancelled = 0
    expected_failures = 0

    case_rows: list[dict[str, Any]] = []
    dim_buckets: dict[str, list[float]] = {dim: [] for dim in HUMAN_REVIEW_DIMENSIONS}
    reviewed_cases = 0

    for row in results:
        case_id = str(row.get('id', 'unknown'))
        metrics = row.get('metrics') or {}
        valid = bool(row.get('validResult'))
        status = str(row.get('status') or ('ok' if valid else 'failed'))
        if status == 'cancelled' or 'cancel' in str(row.get('error') or '').lower():
            cancelled += 1
        if valid:
            succeeded += 1
        else:
            failed += 1
            if row.get('expectationMet'):
                expected_failures += 1

        lat = metrics.get('totalSeconds')
        if lat is None:
            lat = row.get('wallSeconds')
        if valid and isinstance(lat, (int, float)):
            latencies.append(float(lat))

        rss = metrics.get('peakProcessMemoryMb')
        if isinstance(rss, (int, float)):
            rss_values.append(float(rss))

        vram = metrics.get('peakVramMb') or metrics.get('peakGpuMemoryMb')
        if isinstance(vram, (int, float)):
            vram_values.append(float(vram))

        mesh_faces = metrics.get('faces') or (row.get('validatedGeometry') or {}).get('faces')
        mesh_verts = metrics.get('vertices') or (row.get('validatedGeometry') or {}).get('vertices')
        if isinstance(mesh_faces, int):
            faces.append(mesh_faces)
        if isinstance(mesh_verts, int):
            vertices.append(mesh_verts)

        mesh_q = metrics.get('meshQuality') or metrics.get('meshHealth') or {}
        comp = mesh_q.get('components') or mesh_q.get('connectedComponents')
        if isinstance(comp, int):
            components.append(comp)
        degen = mesh_q.get('degenerateFaces')
        if isinstance(degen, int):
            degenerate_total += degen
        if mesh_q.get('watertight') is True:
            watertight_count += 1

        tex_res = str(metrics.get('textureResolution') or 'vertex')
        if valid:
            texture_resolutions[tex_res] = texture_resolutions.get(tex_res, 0) + 1
            if metrics.get('missingMaterial') is True or metrics.get('materials') == 0:
                missing_material_count += 1
            if row.get('exportReimportSuccess', True):
                export_reimport_ok += 1

        review_entry = reviews.get(case_id) or row.get('humanReview')
        review_summary: dict[str, Any] | str = 'pending'
        if isinstance(review_entry, dict) and any(
            isinstance(review_entry.get(dim), (int, float)) for dim in HUMAN_REVIEW_DIMENSIONS
        ):
            reviewed_cases += 1
            review_summary = {}
            for dim in HUMAN_REVIEW_DIMENSIONS:
                val = review_entry.get(dim)
                if isinstance(val, (int, float)):
                    dim_buckets[dim].append(float(val))
                    review_summary[dim] = float(val)
                else:
                    review_summary[dim] = None
            if review_entry.get('notes'):
                review_summary['notes'] = str(review_entry['notes'])

        views_b64: list[str] = []
        glb_path = run_path / case_id / 'mesh.glb'
        if render_multiview and valid and glb_path.is_file():
            try:
                mesh = load_mesh(glb_path)
                for delta in (0, 90, 180, 270):
                    img, _ = render(mesh, {**DEFAULT_CAMERA, 'azimuth': DEFAULT_CAMERA['azimuth'] + delta}, 192)
                    views_b64.append(data_image(img))
            except Exception:
                views_b64 = []

        case_rows.append({
            'id': case_id,
            'category': row.get('category'),
            'validResult': valid,
            'expectationMet': row.get('expectationMet'),
            'error': row.get('error'),
            'latencySeconds': lat,
            'peakRssMb': rss,
            'peakVramMb': vram,
            'faces': mesh_faces,
            'vertices': mesh_verts,
            'components': comp,
            'degenerateFaces': degen,
            'watertight': mesh_q.get('watertight'),
            'textureResolution': tex_res if valid else None,
            'humanReview': review_summary,
            'multiviewRenders': views_b64,
        })

    attempted = len(results)
    mean_review_scores = {
        dim: round(statistics.mean(vals), 3) if vals else None
        for dim, vals in dim_buckets.items()
    }
    return {
        'runName': run_path.name,
        'engine': data.get('engine', 'triposr'),
        'modelRevision': data.get('modelRevision') or (data.get('runtimeSpec') or {}).get('modelRevision'),
        'backend': data.get('backend') or data.get('device', 'unknown'),
        'precision': data.get('precision', 'unknown'),
        'quality': data.get('quality', 'unknown'),
        'hardware': data.get('hardware') or {},
        'datasetId': (data.get('dataset') or {}).get('id'),
        'datasetSha256': data.get('datasetSha256'),
        'attemptedCases': attempted,
        'succeededCases': succeeded,
        'failedCases': failed,
        'expectedFailuresObserved': expected_failures,
        'cancelledCases': cancelled,
        'failureRate': round(failed / attempted, 4) if attempted else None,
        'medianLatencySeconds': round(_median_or_none(latencies), 3) if latencies else None,
        'p95LatencySeconds': round(percentile(latencies, 95), 3) if latencies else None,
        'minLatencySeconds': round(min(latencies), 3) if latencies else None,
        'maxLatencySeconds': round(max(latencies), 3) if latencies else None,
        'peakRssMb': round(max(rss_values), 2) if rss_values else None,
        'peakVramMb': round(max(vram_values), 2) if vram_values else None,
        'medianFaces': _median_or_none(faces),
        'medianVertices': _median_or_none(vertices),
        'medianComponents': _median_or_none(components),
        'totalDegenerateFaces': degenerate_total,
        'watertightCount': watertight_count,
        'textureResolutions': texture_resolutions,
        'missingMaterialCount': missing_material_count,
        'exportReimportSucceeded': export_reimport_ok,
        'humanReview': {
            'rubricScale': '1-5 (null = pending human review)',
            'reviewedCases': reviewed_cases,
            'pendingCases': attempted - reviewed_cases,
            'meanScores': mean_review_scores,
        },
        'cases': case_rows,
    }


def _fmt(val: Any, suffix: str = '') -> str:
    if val is None:
        return 'Pending'
    if isinstance(val, float):
        return f'{val:.2f}{suffix}'
    return f'{val}{suffix}'


def build_benchmark_report(
    run_paths: list[Path],
    output_dir: Path,
    reviews_path: Path | None = None,
    render_multiview: bool = False,
) -> dict[str, Any]:
    """Build cross-engine JSON, Markdown, and offline HTML benchmark reports."""
    if not run_paths:
        raise ValueError('Provide at least one evaluation run directory')
    output_dir = Path(output_dir).resolve()
    output_dir.mkdir(parents=True, exist_ok=True)
    reviews = _load_reviews(reviews_path)

    summaries = [summarize_engine_run(p, reviews=reviews, render_multiview=render_multiview) for p in run_paths]
    report = {
        'schemaVersion': 1,
        'runs': summaries,
        'humanReviewDimensions': list(HUMAN_REVIEW_DIMENSIONS),
    }

    (output_dir / 'benchmark-report.json').write_text(
        json.dumps(report, indent=2, allow_nan=False) + '\n',
        encoding='utf-8',
    )

    md_lines = [
        '# Cross-Engine Benchmark Report',
        '',
        '| Engine | Revision | Backend | Precision | Quality | Succeeded / Attempted | Failure rate | Median latency | p95 latency | Peak RSS (MB) | Peak VRAM (MB) | Reviewed cases |',
        '|---|---|---|---|---|---:|---:|---:|---:|---:|---:|---:|',
    ]
    for s in summaries:
        md_lines.append(
            f"| {s['engine']} | {s.get('modelRevision') or 'unknown'} | {s['backend']} | {s['precision']} | {s['quality']} | "
            f"{s['succeededCases']} / {s['attemptedCases']} | {_fmt(s['failureRate'])} | "
            f"{_fmt(s['medianLatencySeconds'], ' s')} | {_fmt(s['p95LatencySeconds'], ' s')} | "
            f"{_fmt(s['peakRssMb'])} | {_fmt(s['peakVramMb'])} | "
            f"{s['humanReview']['reviewedCases']}/{s['attemptedCases']} |"
        )
    md_lines.append('')
    (output_dir / 'benchmark-report.md').write_text('\n'.join(md_lines), encoding='utf-8')

    rows_html = []
    for s in summaries:
        rows_html.append(
            '<tr>'
            f"<td>{escape(str(s['engine']))}</td>"
            f"<td>{escape(str(s.get('modelRevision') or 'unknown'))}</td>"
            f"<td>{escape(str(s['backend']))}</td>"
            f"<td>{escape(str(s['precision']))}</td>"
            f"<td>{s['succeededCases']}/{s['attemptedCases']}</td>"
            f"<td>{escape(_fmt(s['medianLatencySeconds'], ' s'))}</td>"
            f"<td>{escape(_fmt(s['p95LatencySeconds'], ' s'))}</td>"
            f"<td>{escape(_fmt(s['peakRssMb'], ' MB'))}</td>"
            f"<td>{escape(_fmt(s['peakVramMb'], ' MB'))}</td>"
            f"<td>{s['humanReview']['reviewedCases']}/{s['attemptedCases']}</td>"
            '</tr>'
        )
    case_sections = []
    for s in summaries:
        cards = []
        for c in s['cases']:
            status_cls = 'ok' if c['validResult'] else 'fail'
            imgs_html = ''.join(
                f'<img src="{escape(src)}" alt="{escape(c["id"])} view">'
                for src in c.get('multiviewRenders') or []
            )
            err_html = f'<p class="err">{escape(str(c["error"]))}</p>' if c.get('error') else ''
            cards.append(
                f'<article class="case {status_cls}">'
                f'<h3>{escape(c["id"])} <small>{escape(str(c.get("category") or ""))}</small></h3>'
                f'<p>Status: {"ok" if c["validResult"] else "failed"} · Latency: {escape(_fmt(c.get("latencySeconds"), " s"))} · '
                f'Faces: {escape(_fmt(c.get("faces")))}</p>'
                f'{err_html}<div class="views">{imgs_html}</div>'
                '</article>'
            )
        case_sections.append(f'<section><h2>{escape(s["runName"])} ({escape(str(s["engine"]))})</h2>{"".join(cards)}</section>')

    html = (
        '<!doctype html><html lang="en"><meta charset="utf-8">'
        '<title>Sculpt · Benchmark Report</title>'
        '<style>body{font-family:sans-serif;background:#121418;color:#e2e5ea;padding:24px}'
        'table{border-collapse:collapse;width:100%;margin-bottom:24px}th,td{border:1px solid #333943;padding:8px;text-align:left}'
        '.case{border-top:1px solid #333943;padding:12px 0}.err{color:#ffb094}.views{display:flex;gap:8px;flex-wrap:wrap}'
        '.views img{width:140px;height:140px;border-radius:4px;background:#1b1e23}</style>'
        '<h1>Sculpt Cross-Engine Benchmark Report</h1>'
        '<p>Includes failed cases and pending human-review counts without filtering.</p>'
        '<table><thead><tr><th>Engine</th><th>Revision</th><th>Backend</th><th>Precision</th><th>Passed</th>'
        '<th>Median</th><th>p95</th><th>Peak RSS</th><th>Peak VRAM</th><th>Human Review</th></tr></thead>'
        f'<tbody>{"".join(rows_html)}</tbody></table>'
        f'{"".join(case_sections)}</html>'
    )
    (output_dir / 'benchmark-report.html').write_text(html, encoding='utf-8')
    return report

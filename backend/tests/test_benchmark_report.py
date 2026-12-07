import json

import pytest

from sculpt_eval.benchmark_report import build_benchmark_report, percentile
from sculpt_eval.dataset import DEFAULT_MANIFEST, load_manifest, verify_photo
from sculpt_eval.edge_corpus import STRESS_CATEGORIES, generate_edge_fixtures


def test_preserved_34_photo_cc0_baseline_manifest_remains_intact():
    data = load_manifest(DEFAULT_MANIFEST)
    assert data['id'] == 'sculpt-real-photos-v1'
    assert len(data['cases']) == 34
    assert all(case['license'] == 'CC0-1.0' for case in data['cases'])
    assert all(case['licenseEvidence']['licenseShortName'] == 'CC0' for case in data['cases'])


def test_edge_corpus_generates_all_stress_categories_offline(tmp_path):
    out = tmp_path / 'edge-fixtures'
    manifest = generate_edge_fixtures(out)
    assert manifest['id'] == 'sculpt-edge-cases-v1'
    loaded = load_manifest(out / 'manifest.json')
    assert {c['stressCategory'] for c in loaded['cases']} >= set(STRESS_CATEGORIES)
    empty_cases = [c for c in loaded['cases'] if c['id'] == 'empty-alpha']
    assert len(empty_cases) == 1 and empty_cases[0]['expected'] == 'error'
    for case in loaded['cases']:
        assert verify_photo(case, out / 'manifest.json').is_file()


def test_benchmark_report_computes_p95_failures_and_human_review_without_hiding_errors(tmp_path):
    assert percentile([10.0, 20.0, 30.0, 40.0], 95) == pytest.approx(38.5)
    run_dir = tmp_path / 'trellis-cpp-run'
    run_dir.mkdir(parents=True)
    report_payload = {
        'schemaVersion': 1,
        'engine': 'trellis-cpp',
        'modelRevision': 'a57397bd3d351599d9729fc144b3f87c3f87d65b',
        'backend': 'cpu',
        'precision': 'q4',
        'quality': 'balanced',
        'device': 'cpu',
        'hardware': {'os': 'Windows', 'architecture': 'ARM64', 'chip': 'Snapdragon X Plus'},
        'dataset': {'id': 'sculpt-edge-cases-v1', 'cases': []},
        'datasetSha256': '0' * 64,
        'results': [
            {
                'id': 'rigid-isolated',
                'category': 'rigid-isolated',
                'validResult': True,
                'expectationMet': True,
                'wallSeconds': 10.0,
                'metrics': {
                    'totalSeconds': 10.0,
                    'peakProcessMemoryMb': 1400.0,
                    'peakVramMb': None,
                    'faces': 1200,
                    'vertices': 602,
                    'textureResolution': '1k',
                    'meshQuality': {'components': 1, 'degenerateFaces': 0, 'watertight': True},
                },
            },
            {
                'id': 'thin-structures',
                'category': 'thin-structures',
                'validResult': True,
                'expectationMet': True,
                'wallSeconds': 20.0,
                'metrics': {
                    'totalSeconds': 20.0,
                    'peakProcessMemoryMb': 1600.0,
                    'faces': 1800,
                    'vertices': 902,
                    'textureResolution': '1k',
                    'meshQuality': {'components': 2, 'degenerateFaces': 4, 'watertight': False},
                },
            },
            {
                'id': 'empty-alpha',
                'category': 'empty-alpha',
                'validResult': False,
                'expectationMet': True,
                'error': 'No foreground detected',
            },
        ],
    }
    (run_dir / 'report.json').write_text(json.dumps(report_payload), encoding='utf-8')
    reviews_path = tmp_path / 'reviews.json'
    reviews_path.write_text(
        json.dumps({
            'cases': {
                'rigid-isolated': {
                    'shapeFidelity': 4,
                    'viewConsistency': 4,
                    'unseenSurfacePlausibility': 3,
                    'thinFeaturePreservation': 4,
                    'textureFidelity': 4,
                    'downstreamEditingEase': 4,
                    'overallUsefulness': 4,
                    'notes': 'Clean silhouette',
                }
            }
        }),
        encoding='utf-8',
    )
    out_dir = tmp_path / 'bench-out'
    report = build_benchmark_report([run_dir], out_dir, reviews_path=reviews_path, render_multiview=False)
    summary = report['runs'][0]
    assert summary['engine'] == 'trellis-cpp'
    assert summary['precision'] == 'q4'
    assert summary['attemptedCases'] == 3
    assert summary['succeededCases'] == 2
    assert summary['failedCases'] == 1
    assert summary['expectedFailuresObserved'] == 1
    assert summary['failureRate'] == pytest.approx(1 / 3, rel=1e-3)
    assert summary['medianLatencySeconds'] == pytest.approx(15.0)
    assert summary['p95LatencySeconds'] == pytest.approx(19.5)
    assert summary['peakRssMb'] == pytest.approx(1600.0)
    assert summary['peakVramMb'] is None
    assert summary['totalDegenerateFaces'] == 4
    assert summary['watertightCount'] == 1
    assert summary['humanReview']['reviewedCases'] == 1
    assert summary['humanReview']['pendingCases'] == 2
    assert summary['humanReview']['meanScores']['shapeFidelity'] == pytest.approx(4.0)
    html = (out_dir / 'benchmark-report.html').read_text(encoding='utf-8')
    assert 'empty-alpha' in html
    assert 'No foreground detected' in html
    md = (out_dir / 'benchmark-report.md').read_text(encoding='utf-8')
    assert 'trellis-cpp' in md and 'q4' in md

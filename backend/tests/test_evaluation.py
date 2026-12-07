import copy
import json
from pathlib import Path

import numpy as np
from PIL import Image
import pytest
import trimesh

from sculpt_eval.dataset import DEFAULT_MANIFEST, fetch_photos, load_manifest, sha256, verify_photo
from sculpt_eval.render import DEFAULT_CAMERA, iou, load_mesh, project, render
from sculpt_eval.report import compare, make_reference, read_run


def fixture_run(tmp_path, name='baseline'):
    folder = tmp_path / name
    folder.mkdir()
    job = folder / 'box'
    job.mkdir()
    mesh = trimesh.creation.box(extents=[.8, .8, .8])
    mesh.export(job / 'mesh.glb')
    photo = job / 'source.png'
    Image.new('RGB', (64, 64), 'red').save(photo)
    _, mask = render(load_mesh(job / 'mesh.glb'), DEFAULT_CAMERA)
    pixels = np.full((256, 256, 4), 180, dtype=np.uint8)
    pixels[:, :, 3] = mask * 255
    Image.fromarray(pixels).save(job / 'foreground.png')
    Image.fromarray(pixels[:, :, :3]).save(job / 'input.png')
    (job / 'request.json').write_text(json.dumps({'sourcePath': str(photo)}))
    dataset = {'schemaVersion': 1, 'cases': [{'id': 'box', 'source': str(photo), 'sha256': sha256(photo),
               'category': 'tools', 'license': 'CC0-1.0', 'sourceUrl': 'https://example.test/photo',
               'licenseEvidence': {'test': True}, 'author': 'A < B'}]}
    manifest = folder / 'photos.json'
    manifest.write_text(json.dumps(dataset))
    data = {'schemaVersion': 1, 'dataset': dataset, 'datasetSha256': sha256(manifest),
            'results': [{'id': 'box', 'sourceSha256': sha256(photo), 'validResult': True,
                         'metrics': {'totalSeconds': 2, 'faces': 12, 'vertices': 8, 'peakProcessMemoryMb': 100}}]}
    (folder / 'report.json').write_text(json.dumps(data))
    return folder, data


def test_iou_hand_computed_and_empty():
    assert iou([[1, 0], [1, 0]], [[1, 1], [0, 0]]) == pytest.approx(1 / 3)
    assert iou([[0]], [[0]]) is None
    assert iou([[1]], [[0]]) == 0
    with pytest.raises(ValueError, match='dimensions'):
        iou([[1]], [[1, 1]])


def test_perspective_camera_and_pixel_center_rasterization():
    # At azimuth 0, look from +X: GLB -Z projects right, +Y projects up.
    xy, depth, _ = project(np.array([[0., 0, 0], [0, .2, 0], [0, 0, -.2]]), DEFAULT_CAMERA, 100)
    assert np.allclose(xy[0], [50, 50])
    assert xy[1, 1] < 50 and xy[2, 0] > 50
    assert np.allclose(depth, 1.9)
    with pytest.raises(ValueError, match='near plane'):
        project(np.array([[2., 0, 0]]), DEFAULT_CAMERA, 100)


def test_z_buffer_keeps_nearer_triangle_independent_of_face_order():
    vertices = np.array([[0, -.5, -.5], [0, .5, -.5], [0, 0, .5],
                         [.2, -.5, -.5], [.2, .5, -.5], [.2, 0, .5]])
    faces = np.array([[0, 1, 2], [3, 4, 5]])
    colors = np.array([[1., 0, 0]] * 3 + [[0, 1., 0]] * 3)
    first, mask = render((vertices, faces, colors), size=64)
    second, other_mask = render((vertices, faces[::-1], colors), size=64)
    assert np.array_equal(first, second)
    assert np.array_equal(mask, other_mask)
    assert np.asarray(first)[32, 32, 1] > np.asarray(first)[32, 32, 0]


def test_scene_node_transforms_are_applied(tmp_path):
    scene = trimesh.Scene()
    scene.add_geometry(trimesh.creation.box(), transform=trimesh.transformations.translation_matrix([0, 2, 0]))
    path = tmp_path / 'transformed.glb'
    scene.export(path)
    vertices, _, _ = load_mesh(path)
    assert vertices[:, 1].mean() == pytest.approx(2)


def test_dataset_rejects_restricted_license_duplicate_photos_and_changed_bytes(tmp_path):
    path, data = fixture_run(tmp_path)
    manifest = path / 'photos.json'
    case = load_manifest(manifest)['cases'][0]
    assert verify_photo(case, manifest).is_file()
    Path(case['source']).write_bytes(b'changed')
    with pytest.raises(ValueError, match='changed photo'):
        verify_photo(case, manifest)
    dataset = data['dataset']
    dataset['cases'][0]['license'] = 'CC-BY-NC-4.0'
    manifest.write_text(json.dumps(dataset))
    with pytest.raises(ValueError, match='CC0'):
        load_manifest(manifest)
    dataset['cases'][0]['license'] = 'CC0-1.0'
    duplicate = copy.deepcopy(dataset['cases'][0])
    duplicate['id'] = 'another-box'
    dataset['cases'].append(duplicate)
    manifest.write_text(json.dumps(dataset))
    with pytest.raises(ValueError, match='unique SHA'):
        load_manifest(manifest)


def test_fetch_pins_bytes_and_does_not_leave_a_corrupt_photo(tmp_path, monkeypatch):
    import io
    import urllib.request
    baseline, data = fixture_run(tmp_path)
    case = data['dataset']['cases'][0]
    case['downloadUrl'] = 'https://example.test/photo.png'
    manifest = baseline / 'photos.json'
    manifest.write_text(json.dumps(data['dataset']))
    source = Path(case['source'])
    original = source.read_bytes()
    source.unlink()
    monkeypatch.setattr('sculpt_eval.dataset.time.sleep', lambda _: None)
    monkeypatch.setattr(urllib.request, 'urlopen', lambda *args, **kwargs: io.BytesIO(b'changed source'))
    with pytest.raises(ValueError, match='differs from pinned photo'):
        fetch_photos(manifest)
    assert not source.exists()
    monkeypatch.setattr(urllib.request, 'urlopen', lambda *args, **kwargs: io.BytesIO(original))
    fetch_photos(manifest)
    assert source.read_bytes() == original
    assert not source.with_suffix('.png.part').exists()


def test_comparison_detects_geometry_regression_without_refitting_camera(tmp_path):
    baseline, data = fixture_run(tmp_path)
    reference = tmp_path / 'reference'
    frozen = make_reference(baseline, reference)
    original_reference = (reference / 'reference.json').read_bytes()
    candidate = tmp_path / 'candidate'
    (candidate / 'box').mkdir(parents=True)
    smaller = trimesh.creation.box(extents=[.3, .3, .3])
    smaller.export(candidate / 'box/mesh.glb')
    (candidate / 'report.json').write_text(json.dumps(data))
    result = compare(baseline, candidate, reference, tmp_path / 'comparison')
    assert result['results'][0]['left']['iou'] > .85
    assert result['results'][0]['deltaIou'] < -.5
    assert result['results'][0]['camera'] == frozen['cases'][0]['camera']
    assert (reference / 'reference.json').read_bytes() == original_reference
    html = (tmp_path / 'comparison/index.html').read_text()
    assert 'A &lt; B' in html and 'data:image/png;base64,' in html
    assert '+270°' in html and 'not human ground truth' in html
    assert 'Input used for this mesh' in html and 'Worker device: unknown' in html
    assert result['results'][0]['left']['inputSha256'] == sha256(baseline / 'box/input.png')
    self_check = compare(candidate, candidate, reference, tmp_path / 'self')
    assert self_check['summary']['meanPairedDeltaIou'] == 0


def test_comparison_keeps_failed_cases_and_rejects_mismatched_dataset_or_reference(tmp_path):
    baseline, data = fixture_run(tmp_path)
    reference = tmp_path / 'reference'
    make_reference(baseline, reference)
    candidate = tmp_path / 'candidate'
    candidate.mkdir()
    data['results'][0].update(validResult=False, error='No foreground')
    (candidate / 'report.json').write_text(json.dumps(data))
    report = compare(baseline, candidate, reference, tmp_path / 'failures')
    assert report['summary']['cases'] == 1
    assert report['summary']['scoredPairs'] == 0
    assert report['summary']['right']['meanIouFailuresAsZero'] == 0
    data['datasetSha256'] = 'a' * 64
    (candidate / 'report.json').write_text(json.dumps(data))
    with pytest.raises(ValueError, match='identical hashed dataset'):
        compare(baseline, candidate, reference, tmp_path / 'mismatch')
    (reference / 'box/mask.png').write_bytes(b'damaged')
    with pytest.raises(ValueError, match='reference image changed'):
        compare(baseline, baseline, reference, tmp_path / 'damaged')


def test_run_reader_rejects_source_substitution(tmp_path):
    baseline, data = fixture_run(tmp_path)
    data['results'][0]['sourceSha256'] = 'a' * 64
    (baseline / 'report.json').write_text(json.dumps(data))
    with pytest.raises(ValueError, match='source hashes'):
        read_run(baseline)


def test_insufficient_memory_stops_before_creating_a_run(tmp_path, monkeypatch):
    from sculpt_eval.runner import run
    from types import SimpleNamespace
    import psutil
    baseline, _ = fixture_run(tmp_path)
    monkeypatch.setattr(psutil, 'virtual_memory', lambda: SimpleNamespace(available=2 * 1024 ** 3))
    with pytest.raises(ValueError, match='headroom'):
        run(baseline / 'photos.json', tmp_path / 'should-not-exist', 'balanced')
    assert not (tmp_path / 'should-not-exist').exists()


def test_committed_photo_set_has_required_coverage_and_no_upstream_sources():
    data = load_manifest(DEFAULT_MANIFEST)
    assert 30 <= len(data['cases']) <= 40
    assert {case['category'] for case in data['cases']} >= {'shoes', 'mugs', 'toys', 'plants', 'tools', 'furniture', 'food', 'reflective', 'transparent', 'clutter'}
    assert all(case['license'] == 'CC0-1.0' and 'TripoSR' not in case['downloadUrl'] for case in data['cases'])
    assert all(case['licenseEvidence']['licenseShortName'] == 'CC0' for case in data['cases'])


def test_mask_report_preserves_failures_and_does_not_call_agreement_accuracy(tmp_path):
    from compare_masks import compare as compare_masks
    folders = [tmp_path / 'left-mask', tmp_path / 'right-mask']
    for i, folder in enumerate(folders):
        case = folder / 'sample'; case.mkdir(parents=True)
        Image.new('RGB', (32, 32), 'red').save(case / 'preview.png')
        alpha = np.zeros((32, 32), dtype=np.uint8); alpha[4:28, (4 if i == 0 else 8):28] = 255
        Image.fromarray(alpha).save(case / 'mask.png')
        row = {'id': 'sample', 'sourceSha256': 'source', 'success': True,
               'maskSha256': sha256(case / 'mask.png'), 'totalSeconds': 2 + i, 'peakProcessMemoryMb': 100}
        (folder / 'report.json').write_text(json.dumps({'datasetSha256': 'dataset', 'model': str(i), 'results': [row,
            {'id': 'failed', 'sourceSha256': 'failed-source', 'success': False, 'error': '<failure>'}]}))
    output = tmp_path / 'mask-report'
    report = compare_masks(*folders, output)
    assert report['pairedCases'] == 1
    assert report['independentGroundTruth'] is False
    assert report['results'][0]['maskAgreementIou'] == pytest.approx(20 / 24)
    assert report['results'][1]['maskAgreementIou'] is None
    assert '&lt;failure&gt;' in (output / 'index.html').read_text()
    (folders[0] / 'sample' / 'mask.png').write_bytes(b'changed')
    with pytest.raises(ValueError, match='changed'):
        compare_masks(*folders, tmp_path / 'bad-mask-report')


def test_optional_birefnet_rejects_incomplete_download_before_loading(tmp_path):
    from sculpt_eval.mask_models import verify_birefnet
    model = tmp_path / 'partial.onnx'; model.write_bytes(b'partial download')
    with pytest.raises(ValueError, match='incomplete'):
        verify_birefnet(model)


def test_hardware_probe_failure_stays_unknown_in_evaluation(monkeypatch):
    from sculpt_eval import runner
    from types import SimpleNamespace
    monkeypatch.setattr(runner.platform, 'system', lambda: 'Darwin')
    monkeypatch.setattr(runner.subprocess, 'run', lambda *args, **kwargs: SimpleNamespace(returncode=1, stderr='unavailable', stdout=''))
    info = runner.machine_info()
    assert info['chip'] is None
    assert info['ramBytes'] > 0
    assert 'machdep.cpu.brand_string' in info['probeErrors']


@pytest.mark.parametrize('device', ['mps', 'cpu'])
def test_evaluation_device_reaches_worker_and_report(tmp_path, monkeypatch, device):
    from types import SimpleNamespace
    import benchmark
    from sculpt_eval import runner
    import psutil
    baseline, data = fixture_run(tmp_path)
    source_mesh = (baseline / 'box/mesh.glb').read_bytes()
    second_photo = baseline / 'second.png'
    Image.new('RGB', (64, 64), 'blue').save(second_photo)
    data['dataset']['cases'].append({**data['dataset']['cases'][0], 'id': 'second',
                                    'source': str(second_photo), 'sha256': sha256(second_photo)})
    (baseline / 'photos.json').write_text(json.dumps(data['dataset']))
    actual_run = benchmark.subprocess.run

    def fake_worker(command, **kwargs):
        if '--request' not in command:
            return actual_run(command, **kwargs)
        request = json.loads(Path(command[-1]).read_text())
        assert request['device'] == device
        Path(request['outputPath']).write_bytes(source_mesh)
        return SimpleNamespace(returncode=0, stderr='', stdout=json.dumps(
            {'type': 'result', 'metrics': {'device': device}}))

    monkeypatch.setattr(benchmark.subprocess, 'run', fake_worker)
    monkeypatch.setattr(psutil, 'virtual_memory', lambda: SimpleNamespace(available=8 * 1024**3))
    monkeypatch.setattr(runner, 'machine_info', lambda: {'chip': None})
    output = tmp_path / 'device-run'
    assert runner.run(baseline / 'photos.json', output, 'draft', device=device, case_ids=['box']) == 0
    report = json.loads((output / 'report.json').read_text())
    assert report['device'] == device
    assert report['selectedCaseIds'] == ['box']
    assert len(report['results']) == 1 and len(report['dataset']['cases']) == 2
    assert report['datasetSha256'] == sha256(baseline / 'photos.json')
    assert report['results'][0]['metrics']['device'] == device
    assert report['results'][0]['sourceSha256'] == data['dataset']['cases'][0]['sha256']
    with pytest.raises(ValueError, match='known evaluation'):
        runner.run(baseline / 'photos.json', tmp_path / 'unknown', 'draft', case_ids=['unknown'])
    assert not (tmp_path / 'unknown').exists()


def test_evaluation_does_not_silently_choose_a_device(tmp_path):
    from sculpt_eval.runner import run
    with pytest.raises(ValueError, match='explicit'):
        run(tmp_path / 'absent.json', tmp_path / 'output', 'draft', device='auto')
    assert not (tmp_path / 'output').exists()


def test_textured_glb_renderer_uses_png_orientation_and_color(tmp_path):
    from sculpt_backend.export import export_textured_glb
    # A flat square faces the fixed +X camera. Its top has high V.
    mesh = trimesh.Trimesh(vertices=[[0, -.4, .4], [0, -.4, -.4], [0, .4, -.4], [0, .4, .4]],
                           faces=[[0, 1, 2], [0, 2, 3]], process=False)
    mesh.visual = trimesh.visual.texture.TextureVisuals(uv=[[0, 0], [1, 0], [1, 1], [0, 1]])
    pixels = np.zeros((16, 16, 3), dtype=np.uint8)
    pixels[:8] = [255, 0, 0]
    pixels[8:] = [0, 0, 255]
    path = tmp_path / 'baked.glb'
    export_textured_glb(mesh, Image.fromarray(pixels), path)
    image, mask = render(load_mesh(path), size=64)
    assert mask[24, 32] and mask[40, 32]
    assert np.asarray(image)[24, 32].tolist() == [255, 0, 0]
    assert np.asarray(image)[40, 32].tolist() == [0, 0, 255]


def test_edge_corpus_generates_all_stress_categories_with_valid_hashes(tmp_path):
    from sculpt_eval.edge_corpus import STRESS_CATEGORIES, generate_edge_fixtures
    out = tmp_path / 'edge-fixtures'
    manifest = generate_edge_fixtures(out)
    assert manifest['id'] == 'sculpt-edge-cases-v1'
    loaded = load_manifest(out / 'manifest.json')
    assert {c['stressCategory'] for c in loaded['cases']} >= set(STRESS_CATEGORIES)
    empty_cases = [c for c in loaded['cases'] if c['id'] == 'empty-alpha']
    assert len(empty_cases) == 1 and empty_cases[0]['expected'] == 'error'
    for case in loaded['cases']:
        assert verify_photo(case, out / 'manifest.json').is_file()


def test_benchmark_report_computes_p95_failures_mesh_health_and_human_review(tmp_path):
    from sculpt_eval.benchmark_report import build_benchmark_report, percentile
    assert percentile([10.0, 20.0, 30.0, 40.0], 95) == pytest.approx(38.5)
    run_dir = tmp_path / 'triposr-run'
    (run_dir / 'ok-a').mkdir(parents=True)
    (run_dir / 'ok-b').mkdir(parents=True)
    box = trimesh.creation.box(extents=[.6, .6, .6])
    box.export(run_dir / 'ok-a' / 'mesh.glb')
    box.export(run_dir / 'ok-b' / 'mesh.glb')
    report_payload = {
        'schemaVersion': 1,
        'engine': 'triposr',
        'modelRevision': '5b521936b01fbe1890f6f9baed0254ab6351c04a',
        'backend': 'mps',
        'precision': 'fp16',
        'quality': 'balanced',
        'device': 'mps',
        'hardware': {'os': 'Darwin', 'architecture': 'arm64', 'chip': 'Apple M4'},
        'dataset': {'id': 'sculpt-edge-cases-v1', 'cases': []},
        'datasetSha256': '0' * 64,
        'results': [
            {
                'id': 'ok-a',
                'category': 'rigid-isolated',
                'validResult': True,
                'expectationMet': True,
                'wallSeconds': 10.0,
                'metrics': {
                    'totalSeconds': 10.0,
                    'peakProcessMemoryMb': 3200.0,
                    'faces': 1200,
                    'vertices': 602,
                    'textureResolution': 'vertex',
                    'meshQuality': {'components': 1, 'degenerateFaces': 0, 'watertight': True},
                },
            },
            {
                'id': 'ok-b',
                'category': 'thin-structures',
                'validResult': True,
                'expectationMet': True,
                'wallSeconds': 20.0,
                'metrics': {
                    'totalSeconds': 20.0,
                    'peakProcessMemoryMb': 3800.0,
                    'faces': 1800,
                    'vertices': 902,
                    'textureResolution': '1k',
                    'meshQuality': {'components': 2, 'degenerateFaces': 3, 'watertight': False},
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
                'ok-a': {
                    'shapeFidelity': 4,
                    'viewConsistency': 4,
                    'unseenSurfacePlausibility': 3,
                    'thinFeaturePreservation': 4,
                    'textureFidelity': 3,
                    'downstreamEditingEase': 4,
                    'overallUsefulness': 4,
                    'notes': 'Clean silhouette',
                }
            }
        }),
        encoding='utf-8',
    )
    out_dir = tmp_path / 'bench-out'
    report = build_benchmark_report([run_dir], out_dir, reviews_path=reviews_path, render_multiview=True)
    assert len(report['runs']) == 1
    summary = report['runs'][0]
    assert summary['attemptedCases'] == 3
    assert summary['succeededCases'] == 2
    assert summary['failedCases'] == 1
    assert summary['expectedFailuresObserved'] == 1
    assert summary['failureRate'] == pytest.approx(1 / 3, rel=1e-3)
    assert summary['medianLatencySeconds'] == pytest.approx(15.0)
    assert summary['p95LatencySeconds'] == pytest.approx(19.5)
    assert summary['peakRssMb'] == pytest.approx(3800.0)
    assert summary['totalDegenerateFaces'] == 3
    assert summary['watertightCount'] == 1
    assert summary['humanReview']['reviewedCases'] == 1
    assert summary['humanReview']['pendingCases'] == 2
    assert summary['humanReview']['meanScores']['shapeFidelity'] == pytest.approx(4.0)
    assert len(summary['cases'][0]['multiviewRenders']) == 4
    html = (out_dir / 'benchmark-report.html').read_text(encoding='utf-8')
    assert 'data:image/png;base64,' in html
    assert 'empty-alpha' in html
    assert 'No foreground detected' in html
    assert (out_dir / 'benchmark-report.md').is_file()


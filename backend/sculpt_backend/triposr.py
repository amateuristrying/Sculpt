import json
import hashlib
import os
from pathlib import Path
import sys
import time

from .config import MODEL_REVISION, UPSTREAM_REVISION, SPEC, python_platform_info
from .memory import peak_process_memory_mb

RESOLUTIONS = {profile['id']: profile['resolution'] for profile in SPEC['qualities']}


def extraction_chunk_size(value=None, operation='generate', device='cpu'):
    """Bounded developer benchmark override; native UI never supplies this field."""
    if value is None:
        # Cached refinement loads only the decoder. M4 measurements show ~2×
        # faster 256 extraction here with identical GLBs and <1 GB process RSS.
        # Keep full-model generation and unmeasured CPU behavior conservative.
        return 16384 if operation == 'refine' and device == 'mps' else 4096
    if type(value) is not int or value not in {4096, 8192, 16384}:
        raise ValueError('Query chunk size must be 4096, 8192, or 16384.')
    return value


def generate(request: dict, root: Path, emit) -> dict:
    import numpy as np
    import torch

    from .images import prepare_image
    from .memory import check_memory
    from .refinement import clean_mesh, refinement_settings, check_refinement_memory
    from .scene_cache import CACHE_FILENAME, read_scene_cache, write_scene_cache, validate_source_hash

    started = time.monotonic()
    operation = request.get('operation', 'generate')
    if operation not in {'generate', 'refine'}:
        raise ValueError('Unknown reconstruction operation.')
    quality = request.get('quality', 'draft')
    if quality not in RESOLUTIONS:
        raise ValueError('Unknown geometry quality.')
    settings = refinement_settings(request.get('refinement'), RESOLUTIONS[quality])
    output = Path(request['outputPath'])
    cached_scene, cache_metadata = None, None
    if operation == 'refine':
        cache_path = Path(request['sceneCachePath'])
        if output.parent.resolve() == cache_path.parent.resolve():
            raise ValueError('Refinement must create a new asset, preserving the original.')
        source_sha = validate_source_hash(request.get('sourceSha256'))
        cached_scene, cache_metadata = read_scene_cache(cache_path, source_sha)
    else:
        source = Path(request['sourcePath'])
        if not source.is_file() or source.stat().st_size > 30 * 1024 * 1024:
            raise ValueError('Source image is missing or exceeds 30 MB.')
        source_sha = hashlib.sha256(source.read_bytes()).hexdigest()
        if request.get('sourceSha256') is not None and request['sourceSha256'] != source_sha:
            raise ValueError('The source image changed after import. Import it again.')
    requested_device = request.get("device", "auto")
    if requested_device not in {"auto", "mps", "cuda", "cpu"}:
        raise ValueError("Unsupported compute device.")
    mps_available = hasattr(torch.backends, "mps") and torch.backends.mps.is_available()
    cuda_available = hasattr(torch, "cuda") and torch.cuda.is_available()
    if requested_device == "auto":
        if mps_available:
            device = "mps"
        elif cuda_available:
            device = "cuda"
        else:
            raise ValueError(
                "No supported GPU accelerator (Metal MPS or CUDA) is available; refusing silent CPU fallback."
            )
    else:
        device = requested_device
    if device == "cpu" and request.get("requireExplicitCpuConfirmation") and not request.get("allowCpuFallback"):
        raise ValueError("CPU execution requires explicit user confirmation; refusing silent CPU fallback.")
    if device == "mps" and not mps_available:
        raise ValueError("The PyTorch Metal backend is unavailable on this machine.")
    if device == "cuda" and not cuda_available:
        raise ValueError("The PyTorch CUDA backend is unavailable on this machine.")
    chunk_size = extraction_chunk_size(request.get('queryChunkSize'), operation, device)
    torch.set_num_threads(min(4, os.cpu_count() or 1))
    if device == "mps":
        torch.mps.set_per_process_memory_fraction(0.65)
    elif device == "cuda" and hasattr(torch.cuda, "reset_peak_memory_stats"):
        torch.cuda.reset_peak_memory_stats()
    output.parent.mkdir(parents=True, exist_ok=True)
    import psutil
    available_gb = psutil.virtual_memory().available / (1024**3)
    # An explicit refinement resolution cannot bypass a higher quality's guard.
    memory_quality = 'high' if settings['resolution'] > 128 else 'balanced' if settings['resolution'] > 96 else 'draft'
    if operation == 'refine':
        check_refinement_memory(settings['resolution'], available_gb)
    else:
        check_memory(memory_quality, available_gb)
    mask_sha = cache_metadata.get('maskSha256') if cache_metadata else request.get('maskSha256')
    mask_path = None
    if operation == 'generate' and mask_sha is not None:
        validate_source_hash(mask_sha)
        mask_path = Path(request['maskPath'])
        if mask_path.stat().st_size > 5 * 1024 * 1024 or hashlib.sha256(mask_path.read_bytes()).hexdigest() != mask_sha:
            raise ValueError('The foreground mask changed after approval. Review it again.')
    background = cache_metadata['background'] if cache_metadata else request.get('background', 'auto')
    if operation == 'generate':
        emit('analyzing', 3, 'Preparing your source image' if background == 'keep' else 'Finding the foreground object')
        image = prepare_image(source, output.parent / 'input.png', background, mask_path)
    else:
        emit('analyzing', 3, 'Restoring the saved scene; image reconstruction will be reused')
    prepare_seconds = time.monotonic() - started
    device_label = 'Metal' if device == 'mps' else 'CUDA' if device == 'cuda' else 'CPU'
    emit('loading', 12, f"Loading TripoSR {'surface decoder' if operation == 'refine' else 'model'} on {device_label}")
    model = load_model(root, device, decoder_only=operation == 'refine')
    model.renderer.set_chunk_size(chunk_size)
    loaded_at = time.monotonic()
    emit('geometry', 25, 'Reconstructing geometry from the image' if operation == 'generate' else 'Reusing the saved scene representation')
    with torch.inference_mode():
        scene_codes = model([image], device=device) if operation == 'generate' else torch.from_numpy(cached_scene).to(device)
        if device == "mps":
            torch.mps.synchronize()
        elif device == "cuda":
            torch.cuda.synchronize()
        inferred_at = time.monotonic()
        cache_output = output.parent / CACHE_FILENAME
        write_scene_cache(cache_output, scene_codes.detach().cpu().numpy().astype(np.float32), source_sha, background, mask_sha)
        emit("surface", 55, "Extracting the mesh and vertex colors")
        mesh = model.extract_mesh(scene_codes, True, resolution=settings['resolution'], threshold=settings['densityThreshold'])[0]
        before_cleanup = {'faces': len(mesh.faces), 'vertices': len(mesh.vertices)}
        mesh, cleanup_metrics = clean_mesh(mesh, settings)
        if settings['smoothingIterations'] and settings['textureResolution'] == 'vertex':
            # Re-query color at moved vertices so smoothing does not drag old
            # samples over the surface. mesh remains in TripoSR's Z-up coordinates.
            positions = torch.as_tensor(np.asarray(mesh.vertices), dtype=scene_codes.dtype, device=device)
            mesh.visual.vertex_colors = model.renderer.query_triplane(model.decoder, positions, scene_codes[0])['color'].cpu().numpy()
    if not len(mesh.vertices) or not len(mesh.faces):
        raise ValueError("The model returned an empty mesh. Try a clearer object image.")
    if not np.isfinite(mesh.vertices).all():
        raise ValueError("The generated mesh contains invalid coordinates.")
    texture_metrics = {'textureResolution': 'Vertex colors', 'facesBefore': len(mesh.faces), 'facesAfter': len(mesh.faces), 'reduced': False}
    if settings['textureResolution'] == 'vertex' and settings['targetFaceCount'] is not None:
        from .texture import reduce_mesh
        mesh, reduce_metrics = reduce_mesh(mesh, settings['targetFaceCount'])
        texture_metrics.update(reduce_metrics)
        if reduce_metrics['reduced']:
            positions = torch.as_tensor(np.asarray(mesh.vertices), dtype=scene_codes.dtype, device=device)
            mesh.visual.vertex_colors = model.renderer.query_triplane(model.decoder, positions, scene_codes[0])['color'].cpu().numpy()
    if settings['textureResolution'] != 'vertex':
        from .texture import bake
        resolution = {'1k': 1024, '2k': 2048}[settings['textureResolution']]
        emit('surface', 65, 'Reducing geometry and unwrapping the UV atlas')
        def query_colors(positions):
            with torch.inference_mode():
                points = torch.as_tensor(positions, dtype=scene_codes.dtype, device=device)
                return model.renderer.query_triplane(model.decoder, points, scene_codes[0])['color'].cpu().numpy()

        last_progress = [0]
        def baking_progress(fraction):
            percent = 70 + int(fraction * 20)
            if percent > last_progress[0]:
                emit('surface', percent, 'Baking color from the saved neural scene')
                last_progress[0] = percent

        bake_started = time.monotonic()
        mesh, image, texture_metrics = bake(mesh, resolution, settings['targetFaceCount'], query_colors,
                                             progress=baking_progress)
        texture_metrics['bakeSeconds'] = round(time.monotonic() - bake_started, 2)
    # Diagnostic metrics describe topology; they do not claim semantic accuracy.
    from .texture import topology
    mesh_quality = texture_metrics.get('meshQuality') or topology(mesh)
    extracted_at = time.monotonic()
    emit("preparing", 92, "Writing the reconstructed GLB asset")
    # TripoSR is Z-up. glTF is Y-up. Apply a proper rotation, not a reflection.
    mesh.apply_transform(np.array([[1, 0, 0, 0], [0, 0, 1, 0], [0, -1, 0, 0], [0, 0, 0, 1]], dtype=float))
    mesh.metadata.update({"generator": "Sculpt / TripoSR", "simulated": False, "modelRevision": MODEL_REVISION})
    if settings['textureResolution'] == 'vertex':
        from .export import export_glb
        export_glb(mesh, output)
    else:
        from .export import export_textured_glb
        export_textured_glb(mesh, image, output)
    metrics = {
        "engine": "triposr", "device": device, "quality": quality,
        'operation': operation, 'refinement': settings,
        'queryChunkSize': chunk_size,
        'cleanup': {**cleanup_metrics, **texture_metrics, 'before': before_cleanup,
                    'after': {'faces': len(mesh.faces), 'vertices': len(mesh.vertices)}},
        'canRefine': True, 'sceneCacheSha256': hashlib.sha256(cache_output.read_bytes()).hexdigest(),
        'sourceSha256': source_sha, 'maskSha256': mask_sha,
        "modelRevision": MODEL_REVISION, "sourceRevision": UPSTREAM_REVISION,
        "torchVersion": torch.__version__, "faces": len(mesh.faces), "vertices": len(mesh.vertices),
        "meshQuality": mesh_quality, "availableMemoryGbAtStart": round(available_gb, 2),
        "background": background,
        "materials": 1, "textureResolution": texture_metrics['textureResolution'], "format": "GLB",
        "prepareSeconds": round(prepare_seconds, 2),
        "loadSeconds": round(loaded_at - started - prepare_seconds, 2),
        "inferenceSeconds": round(inferred_at - loaded_at, 2) if operation == 'generate' else 0,
        "surfaceSeconds": round(extracted_at - inferred_at, 2),
        "totalSeconds": round(time.monotonic() - started, 2),
        "peakProcessMemoryMb": peak_process_memory_mb(),
        "fileBytes": output.stat().st_size,
        **python_platform_info(),
    }
    if device == "mps":
        metrics["metalAllocatedMbAtEnd"] = round(torch.mps.current_allocated_memory() / (1024 * 1024), 1)
    elif device == "cuda":
        metrics["cudaVersion"] = torch.version.cuda
        metrics["cudaDeviceName"] = torch.cuda.get_device_name(0)
        metrics["cudaAllocatedMbAtEnd"] = round(torch.cuda.memory_allocated() / (1024 * 1024), 1)
        metrics["cudaPeakAllocatedMb"] = round(torch.cuda.max_memory_allocated() / (1024 * 1024), 1)
    from .files import atomic_write_bytes
    atomic_write_bytes(output.parent / "metrics.json", json.dumps(metrics, indent=2).encode("utf-8"))
    return metrics


def load_model(root, device, *, decoder_only=False):
    """Use the same pinned decoder for jobs and isolated texture evaluation."""
    import torch
    from .marching import install_cpu_operator
    sys.path.insert(0, str(root / "TripoSR"))
    install_cpu_operator()
    from tsr.system import TSR
    from omegaconf import OmegaConf

    config = OmegaConf.load(root / "models" / "triposr" / "config.yaml")
    OmegaConf.resolve(config)
    if decoder_only:
        from tsr.utils import find_class

        class SceneDecoder(TSR):
            # Retain pinned upstream extraction behavior while loading only the
            # modules needed to query a saved scene. No image encoder or transformer.
            def configure(self):
                self.decoder = find_class(self.cfg.decoder_cls)(self.cfg.decoder)
                self.renderer = find_class(self.cfg.renderer_cls)(self.cfg.renderer)
                self.isosurface_helper = None

        model = SceneDecoder(config)
    else:
        model = TSR(config)
    # Only tensors are accepted; never unpickle arbitrary model code.
    checkpoint = torch.load(root / "models" / "triposr" / "model.ckpt", map_location="cpu", weights_only=True, mmap=True)
    if decoder_only:
        checkpoint = {key: value for key, value in checkpoint.items() if key.startswith(('decoder.', 'renderer.'))}
    model.load_state_dict(checkpoint)
    del checkpoint
    model.eval().to(device)
    return model

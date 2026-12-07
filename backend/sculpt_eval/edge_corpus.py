"""Deterministic local stress/edge-case corpus generator for cross-engine evaluation.

Complements (never replaces) the 34-photo CC0 baseline in `backend/evaluation/photos.json`.
Generates self-contained local synthetic stress fixtures covering thin structures,
concavities, occlusion, clutter, reflective/transparent appearance, multi-object failure
probes, steep lighting/viewpoint, and expected empty-alpha rejection.
"""
from __future__ import annotations

import hashlib
import json
from pathlib import Path
from typing import Any

from PIL import Image, ImageDraw

STRESS_CATEGORIES = (
    'rigid-isolated',
    'organic-lobed',
    'thin-structures',
    'transparent-reflective',
    'concave-holes',
    'occluded-subject',
    'cluttered-background',
    'multi-object-failure',
    'extreme-viewpoint-lighting',
    'empty-alpha',
)


def _sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _make_rigid_isolated(size: int = 512) -> Image.Image:
    img = Image.new('RGBA', (size, size), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)
    draw.polygon([(140, 170), (256, 110), (372, 170), (256, 230)], fill=(215, 195, 165, 255))
    draw.polygon([(140, 170), (256, 230), (256, 390), (140, 330)], fill=(175, 152, 124, 255))
    draw.polygon([(372, 170), (256, 230), (256, 390), (372, 330)], fill=(138, 118, 96, 255))
    return img


def _make_organic_lobed(size: int = 512) -> Image.Image:
    img = Image.new('RGBA', (size, size), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)
    draw.ellipse((150, 155, 362, 385), fill=(198, 124, 92, 255))
    draw.ellipse((125, 185, 255, 315), fill=(214, 140, 106, 255))
    draw.ellipse((260, 185, 390, 315), fill=(178, 108, 80, 255))
    draw.ellipse((205, 115, 305, 225), fill=(226, 156, 122, 255))
    return img


def _make_thin_structures(size: int = 512) -> Image.Image:
    img = Image.new('RGBA', (size, size), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)
    # Cup/chair-like silhouette with thin handle & narrow legs
    draw.rounded_rectangle((170, 145, 310, 300), radius=18, fill=(180, 140, 108, 255))
    draw.arc((295, 175, 380, 275), start=270, end=90, fill=(165, 125, 96, 255), width=10)
    for x in (185, 290):
        draw.rectangle((x, 300, x + 10, 415), fill=(132, 98, 72, 255))
    draw.line((195, 145, 240, 95), fill=(150, 175, 110, 255), width=6)
    return img


def _make_transparent_reflective(size: int = 512) -> Image.Image:
    img = Image.new('RGBA', (size, size), (226, 232, 238, 255))
    draw = ImageDraw.Draw(img, 'RGBA')
    draw.rounded_rectangle((190, 145, 322, 385), radius=26, fill=(190, 220, 235, 170), outline=(120, 155, 180, 255), width=4)
    draw.rectangle((225, 105, 287, 150), fill=(175, 205, 222, 190), outline=(110, 145, 170, 255), width=3)
    # Specular highlight streak
    draw.rectangle((210, 165, 226, 365), fill=(255, 255, 255, 230))
    return img.convert('RGB')


def _make_concave_holes(size: int = 512) -> Image.Image:
    img = Image.new('RGBA', (size, size), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)
    draw.ellipse((110, 110, 402, 402), fill=(96, 134, 168, 255))
    # Clear inner cutout creating a torus/ring concavity
    draw.ellipse((195, 195, 317, 317), fill=(0, 0, 0, 0))
    return img


def _make_occluded(size: int = 512, source_chair: Path | None = None) -> Image.Image:
    if source_chair and source_chair.is_file():
        base = Image.open(source_chair).convert('RGBA').resize((size, size))
    else:
        base = _make_rigid_isolated(size)
    draw = ImageDraw.Draw(base)
    draw.rectangle((0, size // 2, size // 2, size), fill=(86, 96, 108, 255))
    return base


def _make_cluttered_background(size: int = 512) -> Image.Image:
    img = Image.new('RGB', (size, size), (146, 134, 118))
    draw = ImageDraw.Draw(img)
    for idx in range(0, size, 32):
        draw.line((idx, 0, size - idx, size), fill=(116, 104, 92), width=6)
        draw.rectangle((idx, (idx * 3) % (size - 40), idx + 24, (idx * 3) % (size - 40) + 32), fill=(166, 154, 136))
    obj = _make_rigid_isolated(size)
    img.paste(obj.convert('RGB'), (0, 0), obj.getchannel('A'))
    return img


def _make_multi_object(size: int = 512, source_chair: Path | None = None, source_teapot: Path | None = None) -> Image.Image:
    canvas = Image.new('RGBA', (768, 512), (172, 162, 148, 255))
    left = Image.open(source_chair).convert('RGBA') if source_chair and source_chair.is_file() else _make_rigid_isolated(420)
    right = Image.open(source_teapot).convert('RGBA') if source_teapot and source_teapot.is_file() else _make_organic_lobed(380)
    left.thumbnail((360, 360))
    right.thumbnail((340, 340))
    canvas.alpha_composite(left, (30, 80))
    canvas.alpha_composite(right, (395, 95))
    return canvas.convert('RGB')


def _make_extreme_lighting(size: int = 512) -> Image.Image:
    img = Image.new('RGBA', (size, size), (22, 24, 28, 255))
    draw = ImageDraw.Draw(img)
    # Steep side-lit silhouette
    draw.polygon([(165, 120), (355, 165), (330, 395), (140, 355)], fill=(38, 42, 48, 255))
    draw.polygon([(165, 120), (235, 140), (210, 372), (140, 355)], fill=(235, 224, 198, 255))
    return img.convert('RGB')


def generate_edge_fixtures(output_dir: Path, source_dir: Path | None = None) -> dict[str, Any]:
    """Create deterministic local edge-case stress fixtures and manifest.json."""
    output_dir = Path(output_dir).resolve()
    output_dir.mkdir(parents=True, exist_ok=True)
    source_chair = (source_dir / 'chair.png') if source_dir else None
    source_teapot = (source_dir / 'teapot.png') if source_dir else None

    specs = [
        ('rigid-isolated', 'rigid-isolated.png', 'rigid-isolated', 'auto', 'mesh',
         'Simple isolated isometric prism fixture'),
        ('organic-lobed', 'organic-lobed.png', 'organic-lobed', 'auto', 'mesh',
         'Organic lobed silhouette fixture'),
        ('thin-structures', 'thin-structures.png', 'thin-structures', 'auto', 'mesh',
         'Thin handle, legs, and stem fixture'),
        ('transparent-reflective', 'transparent-reflective.png', 'transparent-reflective', 'auto', 'mesh',
         'Translucent glass-like silhouette with specular streak'),
        ('concave-holes', 'concave-holes.png', 'concave-holes', 'auto', 'mesh',
         'Annular ring with central through-hole concavity'),
        ('occluded-subject', 'occluded-subject.png', 'occluded-subject', 'auto', 'mesh',
         'Subject partially occluded by foreground rectangle'),
        ('cluttered-background', 'cluttered-background.jpg', 'cluttered-background', 'auto', 'mesh',
         'Rigid subject over high-frequency cluttered backdrop'),
        ('multi-object-failure', 'multi-object.jpg', 'multi-object-failure', 'auto', 'mesh',
         'Two separate objects stress probe (single-object limitation)'),
        ('keep-background-multi', 'multi-object-keep.png', 'multi-object-failure', 'keep', 'mesh',
         'Background preservation mode on multi-object input'),
        ('extreme-viewpoint-lighting', 'extreme-lighting.jpg', 'extreme-viewpoint-lighting', 'auto', 'mesh',
         'High-contrast dark background with steep directional rim light'),
        ('empty-alpha', 'empty.png', 'empty-alpha', 'auto', 'error',
         'Fully transparent input expected to fail foreground extraction cleanly'),
    ]

    builders = {
        'rigid-isolated.png': lambda: _make_rigid_isolated(),
        'organic-lobed.png': lambda: _make_organic_lobed(),
        'thin-structures.png': lambda: _make_thin_structures(),
        'transparent-reflective.png': lambda: _make_transparent_reflective(),
        'concave-holes.png': lambda: _make_concave_holes(),
        'occluded-subject.png': lambda: _make_occluded(source_chair=source_chair),
        'cluttered-background.jpg': lambda: _make_cluttered_background(),
        'multi-object.jpg': lambda: _make_multi_object(source_chair=source_chair, source_teapot=source_teapot),
        'multi-object-keep.png': lambda: _make_multi_object(source_chair=source_chair, source_teapot=source_teapot),
        'extreme-lighting.jpg': lambda: _make_extreme_lighting(),
        'empty.png': lambda: Image.new('RGBA', (512, 512), (0, 0, 0, 0)),
    }

    written_hashes: dict[str, tuple[str, int, int, int]] = {}
    for filename, builder in builders.items():
        target = output_dir / filename
        img = builder()
        if filename.endswith('.jpg'):
            img.convert('RGB').save(target, format='JPEG', quality=92)
        else:
            img.save(target, format='PNG')
        raw = target.read_bytes()
        written_hashes[filename] = (_sha256_bytes(raw), len(raw), img.width, img.height)

    cases = []
    for case_id, filename, stress_cat, bg, expected, notes in specs:
        digest, byte_len, width, height = written_hashes[filename]
        cases.append({
            'id': case_id,
            'source': filename,
            'sha256': digest,
            'bytes': byte_len,
            'width': width,
            'height': height,
            'category': stress_cat,
            'stressCategory': stress_cat,
            'background': bg,
            'expected': expected,
            'license': 'CC0-1.0',
            'sourceUrl': 'local://sculpt-edge-fixtures-v1',
            'licenseEvidence': {
                'provider': 'Generated deterministically locally by Sculpt edge_corpus',
                'synthetic': True,
            },
            'credit': 'Generated locally by Sculpt synthetic edge-case fixture generator (CC0)',
            'notes': notes,
        })

    manifest = {
        'schemaVersion': 1,
        'id': 'sculpt-edge-cases-v1',
        'description': (
            'Synthetic edge-case stress corpus covering rigid, organic, thin, '
            'transparent/reflective, concave, occluded, cluttered, multi-object, '
            'extreme lighting, and expected empty-alpha failure inputs.'
        ),
        'cases': cases,
    }
    manifest_path = output_dir / 'manifest.json'
    manifest_path.write_text(json.dumps(manifest, indent=2) + '\n', encoding='utf-8')
    return manifest

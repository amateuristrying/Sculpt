use base64::{engine::general_purpose::STANDARD, Engine};
use image::ImageDecoder;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    io::{Cursor, Read},
    path::{Path, PathBuf},
};
use tauri::State;

use super::SculptInferenceHarness;

pub const MAX_IMAGE_BYTES: usize = 30 * 1024 * 1024;
pub const MAX_GLB_BYTES: usize = 128 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceValidationCheck {
    pub id: String,
    pub level: String,
    pub title: String,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceGuidance {
    pub exif_orientation: String,
    pub orientation_normalized: bool,
    pub aspect_ratio: f64,
    pub has_alpha: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foreground_coverage_pct: Option<f64>,
    pub touches_edges: bool,
    pub checks: Vec<SourceValidationCheck>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceAsset {
    pub id: String,
    pub name: String,
    pub mime_type: String,
    pub width: u32,
    pub height: u32,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guidance: Option<SourceGuidance>,
}

#[derive(Clone)]
pub struct SourceRecord {
    pub asset: SourceAsset,
    pub path: PathBuf,
}

pub fn decode_source(
    name: String,
    data_url: &str,
    directory: &Path,
) -> Result<SourceRecord, String> {
    if data_url.len() > MAX_IMAGE_BYTES * 4 / 3 + 128 {
        return Err("Source images must be smaller than 30 MB".into());
    }
    let (header, encoded) = data_url.split_once(',').ok_or("Invalid image data")?;
    let (mime, extension, expected) = match header {
        "data:image/png;base64" => ("image/png", "png", image::ImageFormat::Png),
        "data:image/jpeg;base64" => ("image/jpeg", "jpg", image::ImageFormat::Jpeg),
        "data:image/webp;base64" => ("image/webp", "webp", image::ImageFormat::WebP),
        _ => return Err("Choose a PNG, JPG, or WEBP image".into()),
    };
    let bytes = STANDARD
        .decode(encoded)
        .map_err(|_| "Invalid image encoding")?;
    if bytes.is_empty() || bytes.len() > MAX_IMAGE_BYTES {
        return Err("Invalid image size".into());
    }
    if image::guess_format(&bytes).map_err(|_| "Unrecognized image contents")? != expected {
        return Err("Image contents do not match its file type".into());
    }
    let reader = image::ImageReader::with_format(Cursor::new(&bytes), expected);
    let (width, height) = reader
        .into_dimensions()
        .map_err(|_| "Could not read image dimensions")?;
    if width < 16 || height < 16 || u64::from(width) * u64::from(height) > 40_000_000 {
        return Err("Use an image between 16 × 16 and 40 megapixels".into());
    }
    // Decode with bounded allocations to reject corrupt files before admitting a job.
    let mut reader = image::ImageReader::with_format(Cursor::new(&bytes), expected);
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(192 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader
        .into_decoder()
        .map_err(|_| "This image is corrupt or exceeds the decode limit")?;
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut decoded = image::DynamicImage::from_decoder(decoder)
        .map_err(|_| "This image is corrupt or exceeds the decode limit")?;
    decoded.apply_orientation(orientation);
    let (oriented_width, oriented_height) = (decoded.width(), decoded.height());
    let guidance = assess_source_image(&decoded, orientation);

    let id = uuid::Uuid::new_v4().to_string();
    std::fs::create_dir_all(directory).map_err(|e| e.to_string())?;
    let path = directory.join(format!("{id}.{extension}"));
    // Persist raw source bytes untouched so the SHA-256 source identity never changes.
    std::fs::write(&path, &bytes).map_err(|e| format!("Could not store source image: {e}"))?;
    let safe_name = Path::new(&name)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("image");
    let asset = SourceAsset {
        id,
        name: safe_name.chars().take(255).collect(),
        mime_type: mime.into(),
        width: oriented_width,
        height: oriented_height,
        sha256: format!("{:x}", Sha256::digest(&bytes)),
        guidance: Some(guidance),
    };
    Ok(SourceRecord { asset, path })
}

fn orientation_summary(orientation: image::metadata::Orientation) -> (&'static str, &'static str) {
    use image::metadata::Orientation;
    match orientation {
        Orientation::NoTransforms => ("normal", "Normal"),
        Orientation::Rotate90 => ("rotated_90", "90° CW"),
        Orientation::Rotate180 => ("rotated_180", "180°"),
        Orientation::Rotate270 => ("rotated_270", "90° CCW"),
        Orientation::FlipHorizontal => ("flipped_horizontal", "Mirrored horizontally"),
        Orientation::FlipVertical => ("flipped_vertical", "Mirrored vertically"),
        Orientation::Rotate90FlipH => ("rotated_90_flipped", "90° CW + mirrored"),
        Orientation::Rotate270FlipH => ("rotated_270_flipped", "90° CCW + mirrored"),
    }
}

/// Evaluates orientation, resolution, crop/aspect framing, contrast, and alpha
/// without mutating the source file bytes.
pub fn assess_source_image(
    decoded: &image::DynamicImage,
    orientation: image::metadata::Orientation,
) -> SourceGuidance {
    let width = decoded.width().max(1);
    let height = decoded.height().max(1);
    let min_side = width.min(height);
    let max_side = width.max(height);
    let aspect_ratio = ((f64::from(max_side) / f64::from(min_side)) * 100.0).round() / 100.0;

    let (orient_code, orient_label) = orientation_summary(orientation);
    let orientation_normalized = orientation != image::metadata::Orientation::NoTransforms;

    let mut checks = Vec::new();
    if orientation_normalized {
        checks.push(SourceValidationCheck {
            id: "orientation".into(),
            level: "info".into(),
            title: format!("Orientation normalized ({orient_label})"),
            detail: "Preview and mask coordinates follow EXIF orientation while your original source file and SHA-256 hash stay unchanged.".into(),
        });
    } else {
        checks.push(SourceValidationCheck {
            id: "orientation".into(),
            level: "ok".into(),
            title: "Orientation normal".into(),
            detail: "Image upright; preview, mask, and reconstruction coordinates align.".into(),
        });
    }

    if min_side < 128 {
        checks.push(SourceValidationCheck {
            id: "resolution".into(),
            level: "warn".into(),
            title: format!("Very low resolution ({width} × {height})"),
            detail: "Images smaller than 128 px on a side often lose shape and texture detail. Use ≥ 512 px when available.".into(),
        });
    } else if min_side < 512 {
        checks.push(SourceValidationCheck {
            id: "resolution".into(),
            level: "warn".into(),
            title: format!("Moderate resolution ({width} × {height})"),
            detail: "Usable for quick studies; ≥ 512 px on the shortest side preserves cleaner silhouettes and thin edges.".into(),
        });
    } else {
        checks.push(SourceValidationCheck {
            id: "resolution".into(),
            level: "ok".into(),
            title: format!("Resolution good ({width} × {height})"),
            detail: "Adequate pixel resolution for local foreground masking and 3D reconstruction."
                .into(),
        });
    }

    if aspect_ratio > 3.5 {
        checks.push(SourceValidationCheck {
            id: "crop".into(),
            level: "warn".into(),
            title: format!("Extreme aspect ratio ({aspect_ratio:.2}:1)"),
            detail: "Reconstruction models pad inputs to a square frame; extreme wide or tall crops shrink the object. Crop closer to a 1:1–2:1 frame.".into(),
        });
    } else if aspect_ratio > 2.0 {
        checks.push(SourceValidationCheck {
            id: "crop".into(),
            level: "warn".into(),
            title: format!("Wide or tall crop ({aspect_ratio:.2}:1)"),
            detail: "Tighter framing closer to a square around your object helps preserve fine surface detail.".into(),
        });
    } else {
        checks.push(SourceValidationCheck {
            id: "crop".into(),
            level: "ok".into(),
            title: format!("Framing ratio good ({aspect_ratio:.2}:1)"),
            detail: "Proportions fit cleanly inside the square reconstruction frame.".into(),
        });
    }

    let rgba = decoded.to_rgba8();
    let sample_step_x = (width / 64).max(1);
    let sample_step_y = (height / 64).max(1);
    let mut sum_luma = 0.0f64;
    let mut sum_sq = 0.0f64;
    let mut sample_count = 0u64;
    let mut alpha_pixels = 0u64;
    let mut fg_pixels = 0u64;
    let mut border_total = 0u64;
    let mut border_fg = 0u64;

    for y in (0..height).step_by(sample_step_y as usize) {
        for x in (0..width).step_by(sample_step_x as usize) {
            let px = rgba.get_pixel(x, y).0;
            if px[3] < 250 {
                alpha_pixels += 1;
            }
            if px[3] > 32 {
                fg_pixels += 1;
            }
            let is_border = x < sample_step_x
                || y < sample_step_y
                || x + sample_step_x >= width
                || y + sample_step_y >= height;
            if is_border {
                border_total += 1;
                if px[3] > 32 {
                    border_fg += 1;
                }
            }
            let luma =
                0.2126 * f64::from(px[0]) + 0.7152 * f64::from(px[1]) + 0.0722 * f64::from(px[2]);
            sum_luma += luma;
            sum_sq += luma * luma;
            sample_count += 1;
        }
    }

    let has_alpha = alpha_pixels > 0;
    let mut foreground_coverage_pct = None;
    let mut touches_edges = false;

    if sample_count > 0 {
        let mean = sum_luma / sample_count as f64;
        let variance = ((sum_sq / sample_count as f64) - mean * mean).max(0.0);
        let stddev = variance.sqrt();
        if stddev < 4.0 {
            checks.push(SourceValidationCheck {
                id: "contrast".into(),
                level: "warn".into(),
                title: "Low contrast or uniform image".into(),
                detail: "Very little tonal variation was detected. Use a sharp photo with a clear object silhouette against its background.".into(),
            });
        }
    }

    if has_alpha && sample_count > 0 {
        let coverage = ((fg_pixels as f64 / sample_count as f64) * 1000.0).round() / 10.0;
        foreground_coverage_pct = Some(coverage);
        touches_edges = border_total > 0 && (border_fg as f64 / border_total as f64) > 0.12;
        checks.push(SourceValidationCheck {
            id: "alpha".into(),
            level: "info".into(),
            title: format!("Transparency detected ({coverage:.1}% foreground)"),
            detail: "Existing alpha channel will be used directly unless you edit the foreground mask or switch to Keep.".into(),
        });
        if coverage < 5.0 {
            checks.push(SourceValidationCheck {
                id: "alpha-coverage".into(),
                level: "warn".into(),
                title: format!("Subject is small in frame ({coverage:.1}%)"),
                detail: "Crop closer around the object or paint missing foreground regions in Review foreground.".into(),
            });
        }
        if touches_edges {
            checks.push(SourceValidationCheck {
                id: "alpha-edges".into(),
                level: "warn".into(),
                title: "Transparent cutout touches image edges".into(),
                detail: "Leave margin around the silhouette so cut-off edges do not produce open or distorted back surfaces.".into(),
            });
        }
    }

    SourceGuidance {
        exif_orientation: orient_code.into(),
        orientation_normalized,
        aspect_ratio,
        has_alpha,
        foreground_coverage_pct,
        touches_edges,
        checks,
    }
}

#[tauri::command]
pub async fn import_source(
    harness: State<'_, SculptInferenceHarness>,
    name: String,
    data_url: String,
) -> Result<SourceAsset, String> {
    harness
        .library_work(move |library| {
            let directory = library.source_directory()?;
            let record = decode_source(name, &data_url, &directory)?;
            let asset = record.asset.clone();
            let path = record.path.clone();
            if let Err(error) = library.register_source(record) {
                let _ = std::fs::remove_file(path);
                return Err(error);
            }
            Ok(asset)
        })
        .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredSource {
    asset: SourceAsset,
    data_url: String,
    size: u64,
}

#[tauri::command]
pub async fn read_source(
    harness: State<'_, SculptInferenceHarness>,
    source_id: String,
) -> Result<StoredSource, String> {
    harness
        .library_work(move |library| {
            let (asset, bytes) = library.read_source(&source_id)?;
            Ok(StoredSource {
                data_url: format!(
                    "data:{};base64,{}",
                    asset.mime_type,
                    STANDARD.encode(&bytes)
                ),
                size: bytes.len() as u64,
                asset,
            })
        })
        .await
}

pub fn read_valid_glb(path: &Path) -> Result<Vec<u8>, String> {
    let file = std::fs::File::open(path).map_err(|_| "The generated asset is missing")?;
    let length = file.metadata().map_err(|e| e.to_string())?.len();
    if !(20..=MAX_GLB_BYTES as u64).contains(&length) {
        return Err("Invalid generated GLB size".into());
    }
    // Bound the read itself: the file can grow after its metadata was inspected.
    let mut bytes = Vec::with_capacity(length as usize);
    file.take(MAX_GLB_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    validate_glb(&bytes)?;
    Ok(bytes)
}

pub fn validate_glb(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() < 20
        || bytes.len() > MAX_GLB_BYTES
        || &bytes[0..4] != b"glTF"
        || u32::from_le_bytes(bytes[4..8].try_into().unwrap()) != 2
        || u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize != bytes.len()
    {
        return Err("Invalid GLB header".into());
    }
    let json_length = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    if json_length == 0
        || json_length % 4 != 0
        || &bytes[16..20] != b"JSON"
        || json_length > bytes.len() - 20
    {
        return Err("Invalid GLB scene chunk".into());
    }
    let scene: serde_json::Value = serde_json::from_slice(&bytes[20..20 + json_length])
        .map_err(|_| "Invalid GLB scene JSON")?;
    if scene["asset"]["version"] != "2.0" {
        return Err("Generated GLB must use glTF 2.0".into());
    }
    let mut offset = 20 + json_length;
    let mut binary = None;
    while offset < bytes.len() {
        if bytes.len() - offset < 8 {
            return Err("Truncated GLB buffer chunk".into());
        }
        let chunk_length =
            u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize;
        if chunk_length % 4 != 0 || chunk_length > bytes.len() - offset - 8 {
            return Err("Invalid GLB buffer chunk".into());
        }
        if &bytes[offset + 4..offset + 8] == b"BIN\0" {
            if binary.is_some() {
                return Err("Generated GLB has multiple binary buffers".into());
            }
            binary = Some(&bytes[offset + 8..offset + 8 + chunk_length]);
        }
        offset += 8 + chunk_length;
    }
    let binary = binary.ok_or("Generated GLB has no binary buffer")?;
    // A generated asset must be self-contained; loading it must never fetch an
    // arbitrary external texture/buffer URL supplied by a worker.
    for category in ["buffers", "images"] {
        if let Some(entries) = scene.get(category).and_then(|v| v.as_array()) {
            if entries.iter().any(|v| v.get("uri").is_some()) {
                return Err(
                    "External asset references are not allowed in generated GLB files".into(),
                );
            }
        }
    }
    let buffers = scene["buffers"]
        .as_array()
        .ok_or("Generated GLB has no embedded buffer")?;
    if buffers.len() != 1 {
        return Err("Generated GLB must have one embedded buffer".into());
    }
    let declared_length = integer(&buffers[0]["byteLength"])?;
    if declared_length == 0 || declared_length > binary.len() || binary.len() - declared_length > 3
    {
        return Err("Generated GLB buffer length does not match its data".into());
    }
    let binary = &binary[..declared_length];
    validate_embedded_images(&scene, binary)?;
    let meshes = scene["meshes"]
        .as_array()
        .filter(|meshes| !meshes.is_empty())
        .ok_or("Generated GLB has no meshes")?;
    for mesh in meshes {
        let primitives = mesh["primitives"]
            .as_array()
            .filter(|items| !items.is_empty())
            .ok_or("Generated GLB mesh has no primitives")?;
        for primitive in primitives {
            if primitive.get("mode").is_some_and(|mode| mode != 4) {
                return Err("Generated GLB must contain triangle geometry".into());
            }
            let positions = accessor_data(
                &scene,
                &primitive["attributes"]["POSITION"],
                binary,
                "VEC3",
                3,
                &[5126],
            )?;
            if positions.count < 3 {
                return Err("Generated GLB has too few vertices".into());
            }
            for vertex in 0..positions.count {
                if !positions
                    .position(vertex)
                    .iter()
                    .all(|value| value.is_finite())
                {
                    return Err("Generated GLB has non-finite vertex positions".into());
                }
            }
            if let Some(material_index) = primitive.get("material") {
                let material = scene["materials"]
                    .as_array()
                    .and_then(|items| items.get(integer(material_index).ok()?))
                    .ok_or("Invalid GLB material reference")?;
                let texture_refs = [
                    material["pbrMetallicRoughness"].get("baseColorTexture"),
                    material["pbrMetallicRoughness"].get("metallicRoughnessTexture"),
                    material.get("normalTexture"),
                    material.get("occlusionTexture"),
                    material.get("emissiveTexture"),
                ];
                let mut checked_uv = false;
                for texture in texture_refs.into_iter().flatten() {
                    let texture_index = integer(&texture["index"])?;
                    let source = scene["textures"]
                        .as_array()
                        .and_then(|items| items.get(texture_index))
                        .ok_or("Invalid GLB texture reference")?;
                    scene["images"]
                        .as_array()
                        .and_then(|items| items.get(integer(&source["source"]).ok()?))
                        .ok_or("Invalid GLB texture image")?;
                    if texture.get("texCoord").is_some_and(|value| value != 0) {
                        return Err("Generated textures must use TEXCOORD_0".into());
                    }
                    if !checked_uv {
                        let uv = accessor_data(
                            &scene,
                            &primitive["attributes"]["TEXCOORD_0"],
                            binary,
                            "VEC2",
                            2,
                            &[5126],
                        )?;
                        if uv.count != positions.count {
                            return Err("Texture coordinates do not match the vertices".into());
                        }
                        for vertex in 0..uv.count {
                            for axis in 0..2 {
                                let offset = vertex * uv.stride + axis * 4;
                                let value = f32::from_le_bytes(
                                    uv.bytes[offset..offset + 4].try_into().unwrap(),
                                );
                                if !value.is_finite() {
                                    return Err(
                                        "Generated GLB has non-finite texture coordinates".into()
                                    );
                                }
                            }
                        }
                        checked_uv = true;
                    }
                }
            }
            let indices = primitive
                .get("indices")
                .map(|index| accessor_data(&scene, index, binary, "SCALAR", 1, &[5121, 5123, 5125]))
                .transpose()?;
            let count = indices.as_ref().map_or(positions.count, |data| data.count);
            if count < 3 || count % 3 != 0 {
                return Err("Generated GLB has incomplete triangles".into());
            }
            let mut visible_triangle = false;
            for start in (0..count).step_by(3) {
                let mut triangle = [[0.0; 3]; 3];
                for (corner, point) in triangle.iter_mut().enumerate() {
                    let vertex = indices
                        .as_ref()
                        .map_or(start + corner, |data| data.index(start + corner));
                    if vertex >= positions.count {
                        return Err("Generated GLB triangle index is outside its vertices".into());
                    }
                    *point = positions.position(vertex);
                }
                let a: [f64; 3] = std::array::from_fn(|axis| triangle[1][axis] - triangle[0][axis]);
                let b: [f64; 3] = std::array::from_fn(|axis| triangle[2][axis] - triangle[0][axis]);
                visible_triangle |= (0..3).any(|axis| {
                    a[(axis + 1) % 3] * b[(axis + 2) % 3] - a[(axis + 2) % 3] * b[(axis + 1) % 3]
                        != 0.0
                });
            }
            if !visible_triangle {
                return Err("Generated GLB contains only degenerate triangles".into());
            }
        }
    }
    validate_scene_graph(&scene, meshes.len())?;
    Ok(())
}

pub(super) fn integer(value: &serde_json::Value) -> Result<usize, String> {
    value
        .as_u64()
        .and_then(|number| usize::try_from(number).ok())
        .ok_or_else(|| "Generated GLB has an invalid buffer or accessor value".into())
}

pub(super) struct AccessorData<'a> {
    bytes: &'a [u8],
    pub count: usize,
    stride: usize,
    component_bytes: usize,
}

impl AccessorData<'_> {
    pub fn position(&self, index: usize) -> [f64; 3] {
        std::array::from_fn(|axis| {
            let start = index * self.stride + axis * 4;
            f32::from_le_bytes(self.bytes[start..start + 4].try_into().unwrap()) as f64
        })
    }

    pub fn uv(&self, index: usize) -> [f64; 2] {
        std::array::from_fn(|axis| {
            let start = index * self.stride + axis * 4;
            f32::from_le_bytes(self.bytes[start..start + 4].try_into().unwrap()) as f64
        })
    }

    pub fn index(&self, index: usize) -> usize {
        let start = index * self.stride;
        match self.component_bytes {
            1 => self.bytes[start] as usize,
            2 => u16::from_le_bytes(self.bytes[start..start + 2].try_into().unwrap()) as usize,
            _ => u32::from_le_bytes(self.bytes[start..start + 4].try_into().unwrap()) as usize,
        }
    }
}

pub(super) fn accessor_data<'a>(
    scene: &serde_json::Value,
    index: &serde_json::Value,
    binary: &'a [u8],
    kind: &str,
    components: usize,
    allowed_components: &[u64],
) -> Result<AccessorData<'a>, String> {
    let invalid = "Generated GLB has invalid or unsupported geometry accessors";
    let accessor = scene["accessors"]
        .as_array()
        .and_then(|items| items.get(integer(index).ok()?))
        .ok_or(invalid)?;
    let component_type = accessor["componentType"].as_u64().ok_or(invalid)?;
    if accessor["type"] != kind
        || !allowed_components.contains(&component_type)
        || accessor.get("sparse").is_some()
        || accessor.get("normalized").is_some_and(|v| v != false)
    {
        return Err(invalid.into());
    }
    let component_bytes = match component_type {
        5121 => 1,
        5123 => 2,
        _ => 4,
    };
    let element_bytes = component_bytes * components;
    let count = integer(&accessor["count"])?;
    let view = scene["bufferViews"]
        .as_array()
        .and_then(|items| items.get(integer(&accessor["bufferView"]).ok()?))
        .ok_or(invalid)?;
    if view["buffer"] != 0 || count == 0 {
        return Err(invalid.into());
    }
    let view_start = view
        .get("byteOffset")
        .map(integer)
        .transpose()?
        .unwrap_or(0);
    let view_length = integer(&view["byteLength"])?;
    let view_end = view_start
        .checked_add(view_length)
        .filter(|end| *end <= binary.len())
        .ok_or(invalid)?;
    let offset = accessor
        .get("byteOffset")
        .map(integer)
        .transpose()?
        .unwrap_or(0);
    let stride = view
        .get("byteStride")
        .map(integer)
        .transpose()?
        .unwrap_or(element_bytes);
    if stride < element_bytes
        || stride > 252
        || stride % component_bytes != 0
        || view_start % component_bytes != 0
        || offset % component_bytes != 0
    {
        return Err(invalid.into());
    }
    let size = (count - 1)
        .checked_mul(stride)
        .and_then(|v| v.checked_add(element_bytes))
        .ok_or(invalid)?;
    let end = offset
        .checked_add(size)
        .filter(|end| *end <= view_length)
        .ok_or(invalid)?;
    Ok(AccessorData {
        bytes: &binary[view_start..view_end][offset..end],
        count,
        stride,
        component_bytes,
    })
}

fn validate_embedded_images(scene: &serde_json::Value, binary: &[u8]) -> Result<(), String> {
    let Some(images) = scene.get("images") else {
        return Ok(());
    };
    for image in images.as_array().ok_or("Invalid GLB images")? {
        if image["mimeType"] != "image/png" {
            return Err("Generated textures must be embedded PNGs".into());
        }
        let view = scene["bufferViews"]
            .as_array()
            .and_then(|items| items.get(integer(&image["bufferView"]).ok()?))
            .ok_or("Invalid GLB image buffer")?;
        if view["buffer"] != 0 {
            return Err("Invalid GLB image buffer".into());
        }
        let start = view
            .get("byteOffset")
            .map(integer)
            .transpose()?
            .unwrap_or(0);
        let end = start
            .checked_add(integer(&view["byteLength"])?)
            .ok_or("Invalid GLB image length")?;
        let bytes = binary.get(start..end).ok_or("Invalid GLB image bounds")?;
        let reader = image::ImageReader::with_format(Cursor::new(bytes), image::ImageFormat::Png);
        let (width, height) = reader
            .into_dimensions()
            .map_err(|_| "Invalid texture PNG")?;
        if width == 0 || height == 0 || width > 4096 || height > 4096 {
            return Err("Generated texture exceeds 4096 pixels per side".into());
        }
        let mut reader =
            image::ImageReader::with_format(Cursor::new(bytes), image::ImageFormat::Png);
        let mut limits = image::Limits::default();
        limits.max_alloc = Some(128 * 1024 * 1024);
        reader.limits(limits);
        reader
            .decode()
            .map_err(|_| "Cannot decode embedded texture PNG")?;
    }
    Ok(())
}

fn validate_scene_graph(scene: &serde_json::Value, mesh_count: usize) -> Result<(), String> {
    let invalid = "Generated GLB has no valid renderable scene";
    let nodes = scene["nodes"].as_array().ok_or(invalid)?;
    let scene_index = scene.get("scene").map(integer).transpose()?.unwrap_or(0);
    let selected = scene["scenes"]
        .as_array()
        .and_then(|items| items.get(scene_index))
        .ok_or(invalid)?;
    let roots = selected["nodes"].as_array().ok_or(invalid)?;
    let mut stack = Vec::new();
    for root in roots {
        stack.push((integer(root)?, false));
    }
    let mut state = vec![0; nodes.len()];
    let mut has_mesh = false;
    while let Some((index, exiting)) = stack.pop() {
        let node = nodes.get(index).ok_or(invalid)?;
        if exiting {
            state[index] = 2;
            continue;
        }
        if state[index] == 1 {
            return Err("Generated GLB scene graph contains a cycle".into());
        }
        if state[index] == 2 {
            continue;
        }
        state[index] = 1;
        stack.push((index, true));
        if let Some(mesh) = node.get("mesh") {
            if integer(mesh)? >= mesh_count {
                return Err(invalid.into());
            }
            has_mesh = true;
        }
        if let Some(children) = node.get("children") {
            for child in children.as_array().ok_or(invalid)? {
                stack.push((integer(child)?, false));
            }
        }
    }
    if !has_mesh {
        return Err(invalid.into());
    }
    Ok(())
}

#[tauri::command]
pub async fn read_generated_asset(
    harness: State<'_, SculptInferenceHarness>,
    asset_id: String,
) -> Result<tauri::ipc::Response, String> {
    harness
        .library_work(move |library| {
            let path = library.asset_path(&asset_id)?;
            read_valid_glb(&path).map(tauri::ipc::Response::new)
        })
        .await
}

/// Export the native, verified artifact directly. The webview only sends an ID.
#[tauri::command]
pub async fn save_generated_glb(
    app: tauri::AppHandle,
    harness: State<'_, SculptInferenceHarness>,
    asset_id: String,
    default_name: String,
) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let bytes = harness
        .library_work(move |library| read_valid_glb(&library.asset_path(&asset_id)?))
        .await?;
    let name = Path::new(&default_name)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("Sculpt.glb")
        .to_owned();
    tauri::async_runtime::spawn_blocking(move || {
        let Some(selected) = app
            .dialog()
            .file()
            .set_title("Export 3D asset")
            .set_file_name(name)
            .add_filter("Binary glTF", &["glb"])
            .blocking_save_file()
        else {
            return Ok(None);
        };
        let mut path = selected.into_path().map_err(|error| error.to_string())?;
        if path.extension().is_none() {
            path.set_extension("glb");
        }
        std::fs::write(&path, bytes).map_err(|error| format!("Could not save asset: {error}"))?;
        Ok(Some(path.to_string_lossy().into_owned()))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[cfg(test)]
pub(crate) fn test_triangle_glb() -> Vec<u8> {
    let document = serde_json::json!({
        "asset": {"version": "2.0"}, "scene": 0,
        "scenes": [{"nodes": [0]}], "nodes": [{"mesh": 0}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "indices": 1}]}],
        "buffers": [{"byteLength": 40}],
        "bufferViews": [{"buffer": 0, "byteLength": 36}, {"buffer": 0, "byteOffset": 36, "byteLength": 3}],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "type": "VEC3", "count": 3},
            {"bufferView": 1, "componentType": 5121, "type": "SCALAR", "count": 3}
        ]
    });
    let mut binary = Vec::new();
    for coordinate in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
        binary.extend(coordinate.to_le_bytes());
    }
    binary.extend([0, 1, 2, 0]);
    test_encode_glb(&document, &binary)
}

#[cfg(test)]
pub(super) fn test_encode_glb(document: &serde_json::Value, binary: &[u8]) -> Vec<u8> {
    let mut json = serde_json::to_vec(document).unwrap();
    while json.len() % 4 != 0 {
        json.push(b' ');
    }
    let mut bytes = b"glTF".to_vec();
    bytes.extend(2u32.to_le_bytes());
    bytes.extend(((28 + json.len() + binary.len()) as u32).to_le_bytes());
    bytes.extend((json.len() as u32).to_le_bytes());
    bytes.extend(b"JSON");
    bytes.extend(json);
    bytes.extend((binary.len() as u32).to_le_bytes());
    bytes.extend(b"BIN\0");
    bytes.extend(binary);
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn textured_parts() -> (serde_json::Value, Vec<u8>) {
        let (mut document, mut binary) = triangle_parts();
        for value in [0.0f32, 0.0, 1.0, 0.0, 0.0, 1.0] {
            binary.extend(value.to_le_bytes());
        }
        let mut png = Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(2, 2)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let image_length = png.get_ref().len();
        binary.extend(png.into_inner());
        while binary.len() % 4 != 0 {
            binary.push(0);
        }
        document["buffers"][0]["byteLength"] = binary.len().into();
        document["bufferViews"].as_array_mut().unwrap().extend([
            serde_json::json!({"buffer":0, "byteOffset":40, "byteLength":24}),
            serde_json::json!({"buffer":0, "byteOffset":64, "byteLength":image_length}),
        ]);
        document["accessors"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({"bufferView":2,"componentType":5126,"type":"VEC2","count":3}));
        document["images"] = serde_json::json!([{"bufferView":3,"mimeType":"image/png"}]);
        document["textures"] = serde_json::json!([{"source":0}]);
        document["materials"] =
            serde_json::json!([{"pbrMetallicRoughness":{"baseColorTexture":{"index":0}}}]);
        document["meshes"][0]["primitives"][0]["material"] = 0.into();
        document["meshes"][0]["primitives"][0]["attributes"]["TEXCOORD_0"] = 2.into();
        (document, binary)
    }

    #[test]
    fn accepts_baked_texture_and_rejects_broken_image_uv_or_material() {
        let (document, binary) = textured_parts();
        assert!(validate_glb(&test_encode_glb(&document, &binary)).is_ok());
        for category in ["image", "texture", "uv", "material"] {
            let mut bad = document.clone();
            match category {
                "image" => bad["images"][0]["bufferView"] = 99.into(),
                "texture" => bad["textures"][0]["source"] = 99.into(),
                "uv" => bad["accessors"][2]["count"] = 2.into(),
                _ => bad["meshes"][0]["primitives"][0]["material"] = 99.into(),
            }
            assert!(
                validate_glb(&test_encode_glb(&bad, &binary)).is_err(),
                "{category}"
            );
        }
        let mut corrupt = binary.clone();
        corrupt[64..].fill(0);
        assert!(validate_glb(&test_encode_glb(&document, &corrupt)).is_err());
        let mut invalid_uv = binary.clone();
        invalid_uv[40..44].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(validate_glb(&test_encode_glb(&document, &invalid_uv)).is_err());

        // Also validate non-baseColor material maps (normalTexture, metallicRoughnessTexture).
        for bad_map in ["normalTexture", "metallicRoughnessTexture"] {
            let mut bad = document.clone();
            if bad_map == "normalTexture" {
                bad["materials"][0]["normalTexture"] = serde_json::json!({"index": 99});
            } else {
                bad["materials"][0]["pbrMetallicRoughness"]["metallicRoughnessTexture"] =
                    serde_json::json!({"index": 99});
            }
            assert!(
                validate_glb(&test_encode_glb(&bad, &binary)).is_err(),
                "{bad_map}"
            );
        }
    }

    #[test]
    #[ignore = "Requires a real local reconstruction asset"]
    fn validates_real_textured_asset() {
        let path = std::env::var("SCULPT_TEST_TEXTURED_GLB").expect("Set SCULPT_TEST_TEXTURED_GLB");
        validate_glb(&std::fs::read(path).unwrap()).unwrap();
    }

    #[test]
    fn invalid_sources_are_rejected_before_writing() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        for data in [
            "data:text/plain;base64,YWJj",
            "data:image/png;base64,!!!!!",
            "data:image/jpeg;base64,aGVsbG8=",
        ] {
            assert!(decode_source("../../bad".into(), data, &dir).is_err());
        }
        assert!(!dir.exists());
    }

    #[test]
    fn rejects_empty_or_external_mesh_results() {
        assert!(validate_glb(&[]).is_err());
        let (mut document, binary) = triangle_parts();
        document["buffers"][0]["uri"] = "https://example.org/private".into();
        let bytes = test_encode_glb(&document, &binary);
        assert!(validate_glb(&bytes).unwrap_err().contains("External"));
    }

    fn triangle_parts() -> (serde_json::Value, Vec<u8>) {
        let bytes = test_triangle_glb();
        let json_length = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        (
            serde_json::from_slice(&bytes[20..20 + json_length]).unwrap(),
            bytes[28 + json_length..].to_vec(),
        )
    }

    #[test]
    fn accepts_renderable_indexed_and_nonindexed_geometry() {
        assert!(validate_glb(&test_triangle_glb()).is_ok());
        let (mut document, binary) = triangle_parts();
        document["meshes"][0]["primitives"][0]
            .as_object_mut()
            .unwrap()
            .remove("indices");
        assert!(validate_glb(&test_encode_glb(&document, &binary)).is_ok());
    }

    #[test]
    fn rejects_mesh_shells_and_unrenderable_scenes() {
        let (document, binary) = triangle_parts();
        for category in ["primitives", "nodes", "cycle", "mode"] {
            let mut changed = document.clone();
            match category {
                "primitives" => changed["meshes"][0]["primitives"] = serde_json::json!([]),
                "nodes" => changed["scenes"][0]["nodes"] = serde_json::json!([]),
                "cycle" => changed["nodes"][0]["children"] = serde_json::json!([0]),
                _ => changed["meshes"][0]["primitives"][0]["mode"] = 0.into(),
            }
            assert!(
                validate_glb(&test_encode_glb(&changed, &binary)).is_err(),
                "{category}"
            );
        }
    }

    #[test]
    fn rejects_accessor_overflows_and_invalid_triangle_indices() {
        let (document, binary) = triangle_parts();
        for field in ["byteOffset", "count", "bufferView"] {
            let mut changed = document.clone();
            changed["accessors"][0][field] = u64::MAX.into();
            assert!(
                validate_glb(&test_encode_glb(&changed, &binary)).is_err(),
                "{field}"
            );
        }
        let mut invalid_indices = binary;
        invalid_indices[38] = 3;
        assert!(validate_glb(&test_encode_glb(&document, &invalid_indices))
            .unwrap_err()
            .contains("index"));
    }

    #[test]
    fn rejects_nonfinite_positions_and_all_degenerate_triangles() {
        let (document, mut binary) = triangle_parts();
        binary[..4].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(validate_glb(&test_encode_glb(&document, &binary))
            .unwrap_err()
            .contains("non-finite"));
        binary[..36].fill(0);
        assert!(validate_glb(&test_encode_glb(&document, &binary))
            .unwrap_err()
            .contains("degenerate"));
    }

    fn minimal_exif_orientation_jpeg(width: u32, height: u32, orientation_tag: u16) -> Vec<u8> {
        let mut raw = Cursor::new(Vec::new());
        image::RgbImage::from_pixel(width, height, image::Rgb([220, 140, 40]))
            .write_to(&mut raw, image::ImageFormat::Jpeg)
            .unwrap();
        let jpeg = raw.into_inner();
        assert_eq!(&jpeg[0..2], &[0xff, 0xd8]);
        let mut tiff = Vec::new();
        tiff.extend_from_slice(b"II"); // Little-endian TIFF
        tiff.extend_from_slice(&42u16.to_le_bytes());
        tiff.extend_from_slice(&8u32.to_le_bytes()); // IFD0 offset
        tiff.extend_from_slice(&1u16.to_le_bytes()); // 1 IFD entry
        tiff.extend_from_slice(&0x0112u16.to_le_bytes()); // Orientation tag
        tiff.extend_from_slice(&3u16.to_le_bytes()); // SHORT
        tiff.extend_from_slice(&1u32.to_le_bytes()); // count = 1
        tiff.extend_from_slice(&orientation_tag.to_le_bytes());
        tiff.extend_from_slice(&0u16.to_le_bytes());
        tiff.extend_from_slice(&0u32.to_le_bytes()); // next IFD = 0
        let mut app1 = Vec::new();
        app1.extend_from_slice(b"Exif\0\0");
        app1.extend_from_slice(&tiff);
        let len = (app1.len() + 2) as u16;
        let mut out = Vec::new();
        out.extend_from_slice(&jpeg[0..2]);
        out.extend_from_slice(&[0xff, 0xe1]);
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(&app1);
        out.extend_from_slice(&jpeg[2..]);
        out
    }

    #[test]
    fn decode_source_normalizes_exif_orientation_and_preserves_original_sha256() {
        let dir = std::env::temp_dir().join(format!("sculpt-exif-{}", uuid::Uuid::new_v4()));
        let jpeg = minimal_exif_orientation_jpeg(40, 80, 6); // 90 deg CW -> 80x40 oriented
        let expected_sha = format!("{:x}", Sha256::digest(&jpeg));
        let data_url = format!("data:image/jpeg;base64,{}", STANDARD.encode(&jpeg));
        let record = decode_source("portrait.jpg".into(), &data_url, &dir).unwrap();
        assert_eq!(record.asset.width, 80);
        assert_eq!(record.asset.height, 40);
        assert_eq!(record.asset.sha256, expected_sha);
        assert_eq!(std::fs::read(&record.path).unwrap(), jpeg);
        let guidance = record.asset.guidance.expect("guidance populated");
        assert!(guidance.orientation_normalized);
        assert_eq!(guidance.exif_orientation, "rotated_90");
        assert_eq!(guidance.aspect_ratio, 2.0);
        assert!(guidance
            .checks
            .iter()
            .any(|c| c.id == "orientation" && c.level == "info"));
        assert!(guidance
            .checks
            .iter()
            .any(|c| c.id == "resolution" && c.level == "warn"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn decode_source_flags_extreme_crop_low_contrast_and_alpha_border_clipping() {
        let dir = std::env::temp_dir().join(format!("sculpt-guidance-{}", uuid::Uuid::new_v4()));
        let mut rgba = image::RgbaImage::from_pixel(640, 128, image::Rgba([140, 140, 140, 0]));
        for y in 0..128 {
            for x in 0..40 {
                rgba.put_pixel(x, y, image::Rgba([140, 140, 140, 255]));
            }
        }
        let mut png = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(rgba)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let bytes = png.into_inner();
        let expected_sha = format!("{:x}", Sha256::digest(&bytes));
        let record = decode_source(
            "wide-cutout.png".into(),
            &format!("data:image/png;base64,{}", STANDARD.encode(&bytes)),
            &dir,
        )
        .unwrap();
        assert_eq!(record.asset.sha256, expected_sha);
        let guidance = record.asset.guidance.unwrap();
        assert!(!guidance.orientation_normalized);
        assert_eq!(guidance.aspect_ratio, 5.0);
        assert!(guidance.has_alpha);
        assert!(guidance.touches_edges);
        assert!(guidance
            .checks
            .iter()
            .any(|c| c.id == "crop" && c.level == "warn"));
        assert!(guidance
            .checks
            .iter()
            .any(|c| c.id == "alpha-edges" && c.level == "warn"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

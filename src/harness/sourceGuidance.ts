import type { MaskVersion, SourceGuidance, SourceValidationCheck } from './types'

export interface InputTip {
  kind: 'good' | 'avoid'
  label: string
  detail: string
}

export const INPUT_PREPARATION_TIPS: readonly InputTip[] = [
  {
    kind: 'good',
    label: 'One isolated object',
    detail: 'Keep a single clear subject in the frame without overlapping people or props.',
  },
  {
    kind: 'good',
    label: 'Visible silhouette & margin',
    detail: 'Leave space around all sides of the object so edges and thin handles are not clipped.',
  },
  {
    kind: 'good',
    label: 'Adequate resolution & lighting',
    detail: 'Use a sharp image (≥ 512 px shortest side) with even lighting and minimal occlusion.',
  },
  {
    kind: 'avoid',
    label: 'Avoid cluttered scenes & crops',
    detail: 'Multiple objects, cut-off borders, extreme wide/tall crops, and harsh glare degrade geometry.',
  },
] as const

export interface MaskFramingSummary {
  coveragePct: number
  touchesEdges: boolean
  edgeContactSides: string[]
  warnings: string[]
}

/**
 * Evaluates live mask canvas pixels (RGBA ImageData where red/luma channel encodes
 * foreground mask intensity) for coverage and border clipping warnings.
 */
export function analyzeMaskPixels(
  data: Uint8ClampedArray,
  width: number,
  height: number,
  background: 'auto' | 'keep' = 'auto',
): MaskFramingSummary {
  const total = width * height
  if (total <= 0 || data.length < total * 4) {
    return {
      coveragePct: 0,
      touchesEdges: false,
      edgeContactSides: [],
      warnings: ['Mask buffer is empty.'],
    }
  }

  let fg = 0
  for (let i = 0; i < total * 4; i += 4) {
    if (data[i] > 32) fg += 1
  }
  const coveragePct = Math.round((fg / total) * 1000) / 10

  let top = 0
  let bottom = 0
  let left = 0
  let right = 0
  for (let x = 0; x < width; x += 1) {
    if (data[x * 4] > 32) top += 1
    if (data[((height - 1) * width + x) * 4] > 32) bottom += 1
  }
  for (let y = 0; y < height; y += 1) {
    if (data[y * width * 4] > 32) left += 1
    if (data[(y * width + (width - 1)) * 4] > 32) right += 1
  }

  const edgeContactSides: string[] = []
  if (top / width > 0.15) edgeContactSides.push('top')
  if (bottom / width > 0.15) edgeContactSides.push('bottom')
  if (left / height > 0.15) edgeContactSides.push('left')
  if (right / height > 0.15) edgeContactSides.push('right')
  const touchesEdges = edgeContactSides.length > 0

  const warnings: string[] = []
  if (coveragePct < 5.0) {
    warnings.push(
      `Foreground covers only ${coveragePct.toFixed(1)}% of the frame — paint missing parts or crop closer.`,
    )
  } else if (background === 'auto' && coveragePct > 92.0) {
    warnings.push(
      `Foreground covers ${coveragePct.toFixed(1)}% of the frame — erase leftover background or switch to Keep.`,
    )
  }
  if (background === 'auto' && touchesEdges) {
    warnings.push(
      `Foreground touches the ${edgeContactSides.join('/')} edge${edgeContactSides.length > 1 ? 's' : ''} — clipped silhouettes may produce open back faces.`,
    )
  }

  return { coveragePct, touchesEdges, edgeContactSides, warnings }
}

/**
 * Fallback source assessment for browser preview / demo sources when native Rust
 * `SourceAsset.guidance` is unavailable.
 */
export function assessBrowserSource(
  width: number,
  height: number,
  options?: { hasAlpha?: boolean; lowContrast?: boolean },
): SourceGuidance {
  const safeW = Math.max(1, Math.round(width))
  const safeH = Math.max(1, Math.round(height))
  const minSide = Math.min(safeW, safeH)
  const maxSide = Math.max(safeW, safeH)
  const aspectRatio = Math.round((maxSide / minSide) * 100) / 100
  const checks: SourceValidationCheck[] = [
    {
      id: 'orientation',
      level: 'ok',
      title: 'Orientation normal',
      detail: 'Preview and mask coordinates align.',
    },
  ]

  if (minSide < 128) {
    checks.push({
      id: 'resolution',
      level: 'warn',
      title: `Very low resolution (${safeW} × ${safeH})`,
      detail: 'Images smaller than 128 px on a side often lose shape detail. Use ≥ 512 px when available.',
    })
  } else if (minSide < 512) {
    checks.push({
      id: 'resolution',
      level: 'warn',
      title: `Moderate resolution (${safeW} × ${safeH})`,
      detail: 'Usable for quick studies; ≥ 512 px on the shortest side preserves cleaner silhouettes.',
    })
  } else {
    checks.push({
      id: 'resolution',
      level: 'ok',
      title: `Resolution good (${safeW} × ${safeH})`,
      detail: 'Adequate pixel resolution for foreground masking and 3D reconstruction.',
    })
  }

  if (aspectRatio > 3.5) {
    checks.push({
      id: 'crop',
      level: 'warn',
      title: `Extreme aspect ratio (${aspectRatio.toFixed(2)}:1)`,
      detail: 'Models normalize to a square frame; crop closer to 1:1–2:1 so the object is not shrunk.',
    })
  } else if (aspectRatio > 2.0) {
    checks.push({
      id: 'crop',
      level: 'warn',
      title: `Wide or tall crop (${aspectRatio.toFixed(2)}:1)`,
      detail: 'Tighter framing closer to a square helps preserve fine surface detail.',
    })
  } else {
    checks.push({
      id: 'crop',
      level: 'ok',
      title: `Framing ratio good (${aspectRatio.toFixed(2)}:1)`,
      detail: 'Proportions fit cleanly inside the square reconstruction frame.',
    })
  }

  if (options?.lowContrast) {
    checks.push({
      id: 'contrast',
      level: 'warn',
      title: 'Low contrast or uniform image',
      detail: 'Use a sharp photo with a clear object silhouette against its background.',
    })
  }

  if (options?.hasAlpha) {
    checks.push({
      id: 'alpha',
      level: 'info',
      title: 'Transparency detected',
      detail: 'Existing alpha channel will isolate the subject unless you edit the mask or switch to Keep.',
    })
  }

  return {
    exifOrientation: 'normal',
    orientationNormalized: false,
    aspectRatio,
    hasAlpha: !!options?.hasAlpha,
    foregroundCoveragePct: null,
    touchesEdges: false,
    checks,
  }
}

export function formatMaskVersionLabel(version: Pick<MaskVersion, 'version' | 'origin' | 'coveragePct'>): string {
  const originLabel = version.origin === 'auto' ? 'Auto' : version.origin === 'keep' ? 'Keep' : 'Edited'
  return `v${version.version} · ${originLabel} (${Math.round(version.coveragePct)}%)`
}

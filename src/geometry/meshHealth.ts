import type { BufferGeometry } from 'three'
import type { ImportedAsset } from './importedAsset'
import type {
  GeneratedAsset,
  HealthCheckStatus,
  MeshHealthCheck,
  MeshHealthReport,
  NormalsStatus,
  RefinementSettings,
  RefinementTradeoff,
  ValidationWarning,
} from '../harness/types'

const MAX_BROWSER_TOPOLOGY_FACES = 150_000
const DEGENERATE_AREA_THRESHOLD = 1e-12

export function defaultRefinementSettings(asset?: GeneratedAsset | null): RefinementSettings {
  const saved = asset?.metrics?.refinement
  return {
    resolution: saved?.resolution ?? asset?.metrics?.resolution ?? 128,
    densityThreshold: saved?.densityThreshold ?? 25,
    removeSmallComponents: saved?.removeSmallComponents ?? false,
    smoothingIterations: saved?.smoothingIterations ?? 0,
    textureResolution: saved?.textureResolution ?? 'vertex',
    targetFaceCount: saved?.targetFaceCount ?? null,
    scaleFactor: saved?.scaleFactor ?? 1,
    upAxis: saved?.upAxis ?? 'keep',
    rotationDeg: saved?.rotationDeg ?? [0, 0, 0],
    centerOnFloor: saved?.centerOnFloor ?? false,
    fixNormals: saved?.fixNormals ?? false,
  }
}

export function normalizeRefinementSettings(settings: RefinementSettings): RefinementSettings {
  return {
    resolution: settings.resolution,
    densityThreshold: settings.densityThreshold,
    removeSmallComponents: !!settings.removeSmallComponents,
    smoothingIterations: settings.smoothingIterations,
    textureResolution: settings.textureResolution ?? 'vertex',
    targetFaceCount: settings.targetFaceCount ?? null,
    scaleFactor: settings.scaleFactor ?? 1,
    upAxis: settings.upAxis ?? 'keep',
    rotationDeg: settings.rotationDeg ?? [0, 0, 0],
    centerOnFloor: !!settings.centerOnFloor,
    fixNormals: !!settings.fixNormals,
  }
}

export function hasPostMeshTransform(settings: RefinementSettings): boolean {
  const scale = settings.scaleFactor ?? 1
  const rot = settings.rotationDeg ?? [0, 0, 0]
  return (
    Math.abs(scale - 1) > 1e-6 ||
    (settings.upAxis ?? 'keep') !== 'keep' ||
    rot.some((deg) => Math.abs(deg) > 1e-6) ||
    !!settings.centerOnFloor ||
    !!settings.fixNormals
  )
}

export function hasRefinementEdits(
  settings: RefinementSettings,
  baseline: RefinementSettings,
): boolean {
  const a = normalizeRefinementSettings(settings)
  const b = normalizeRefinementSettings(baseline)
  return (
    a.resolution !== b.resolution ||
    Math.abs(a.densityThreshold - b.densityThreshold) > 1e-6 ||
    a.removeSmallComponents !== b.removeSmallComponents ||
    a.smoothingIterations !== b.smoothingIterations ||
    a.textureResolution !== b.textureResolution ||
    a.targetFaceCount !== b.targetFaceCount ||
    Math.abs((a.scaleFactor ?? 1) - (b.scaleFactor ?? 1)) > 1e-6 ||
    a.upAxis !== b.upAxis ||
    (a.rotationDeg ?? [0, 0, 0]).some((v, idx) => Math.abs(v - (b.rotationDeg ?? [0, 0, 0])[idx]) > 1e-6) ||
    a.centerOnFloor !== b.centerOnFloor ||
    a.fixNormals !== b.fixNormals
  )
}

export function decodeBase64Glb(base64: string): ArrayBuffer {
  const binary = atob(base64)
  const bytes = new Uint8Array(binary.length)
  for (let i = 0; i < binary.length; i++) {
    bytes[i] = binary.charCodeAt(i)
  }
  return bytes.buffer
}

export function computeRefinementTradeoffs(
  settings: RefinementSettings,
  options: {
    before?: MeshHealthReport | null
    after?: MeshHealthReport | null
    baseline?: RefinementSettings | null
    canSceneExtract?: boolean
    reductionLimited?: boolean
  } = {},
): RefinementTradeoff[] {
  const norm = normalizeRefinementSettings(settings)
  const base = options.baseline
  const list: RefinementTradeoff[] = []

  const sceneChanged =
    !!options.canSceneExtract &&
    (!base ||
      norm.resolution !== base.resolution ||
      Math.abs(norm.densityThreshold - base.densityThreshold) > 1e-6 ||
      norm.textureResolution !== base.textureResolution)

  if (sceneChanged) {
    list.push({
      severity: 'info',
      title: 'Neural scene re-extraction',
      detail: `Re-extracts from the saved scene at ${norm.resolution} grid (density ${norm.densityThreshold}). Higher resolution uses more memory; lower density thickens surfaces and may merge close parts.`,
    })
  }
  if (norm.smoothingIterations > 0) {
    list.push({
      severity: 'warn',
      title: `Smoothing (${norm.smoothingIterations} iterations)`,
      detail: 'Taubin smoothing reduces stair-stepping and surface noise, but softens sharp creases and fine edges.',
    })
  }
  if (norm.removeSmallComponents) {
    list.push({
      severity: 'warn',
      title: 'Tiny fragment removal',
      detail: 'Drops disconnected pieces below 0.5% of total surface area. Small intentional detached details may be removed.',
    })
  }
  if (norm.targetFaceCount != null) {
    if (options.reductionLimited && options.after) {
      list.push({
        severity: 'warn',
        title: 'Face reduction stopped early',
        detail: `Stopped at ${options.after.faceCount.toLocaleString()} faces (target ${norm.targetFaceCount.toLocaleString()}) to preserve manifold topology and thin features.`,
      })
    } else {
      list.push({
        severity: 'warn',
        title: `Face reduction (target ${norm.targetFaceCount.toLocaleString()})`,
        detail: 'Lowers triangle count for faster export and rendering, but can simplify silhouette curves and thin features.',
      })
    }
  }
  if (norm.textureResolution && norm.textureResolution !== 'vertex') {
    list.push({
      severity: 'info',
      title: `Baked ${norm.textureResolution.toUpperCase()} color texture`,
      detail: 'Projects color from the saved neural scene onto UVs. Texture baking does not repair open boundaries or non-manifold geometry.',
    })
  }
  if (hasPostMeshTransform(norm)) {
    const ops: string[] = []
    if (Math.abs((norm.scaleFactor ?? 1) - 1) > 1e-6) ops.push(`scale ${(norm.scaleFactor ?? 1).toFixed(2)}x`)
    if (norm.upAxis && norm.upAxis !== 'keep') ops.push(`up-axis ${norm.upAxis}`)
    if ((norm.rotationDeg ?? [0, 0, 0]).some((a) => Math.abs(a) > 1e-6)) {
      const r = norm.rotationDeg ?? [0, 0, 0]
      ops.push(`rotation [${r[0]}°, ${r[1]}°, ${r[2]}°]`)
    }
    if (norm.centerOnFloor) ops.push('center on floor')
    if (norm.fixNormals) ops.push('normals & degenerate cleanup')
    list.push({
      severity: 'info',
      title: 'Geometry transform & normals',
      detail: `Applies ${ops.join(', ')} into a new saved version while preserving the parent version.`,
    })
  }

  const report = options.after ?? options.before
  if (report?.checks.some((c) => c.status === 'unknown')) {
    list.push({
      severity: 'info',
      title: 'Unmeasured checks remain Unknown',
      detail: 'Checks marked Unknown (such as self-intersections, or outward orientation on open surfaces) are never assumed to pass.',
    })
  }
  return list
}

class DisjointSet {
  parent: number[]
  constructor(n: number) {
    this.parent = Array.from({ length: n }, (_, i) => i)
  }
  find(x: number): number {
    while (this.parent[x] !== x) {
      this.parent[x] = this.parent[this.parent[x]]
      x = this.parent[x]
    }
    return x
  }
  union(a: number, b: number) {
    const ra = this.find(a)
    const rb = this.find(b)
    if (ra !== rb) this.parent[rb] = ra
  }
}

export function inspectGeometriesHealth(
  geometries: BufferGeometry[],
  coordinateSystem = 'glTF Y-up',
): MeshHealthReport {
  let vertexCount = 0
  let faceCount = 0
  const min: [number, number, number] = [Infinity, Infinity, Infinity]
  const max: [number, number, number] = [-Infinity, -Infinity, -Infinity]
  let hasVertexNormals = geometries.length > 0
  let invalidNormalCount = 0
  let degenerateFaces = 0

  const positions: [number, number, number][] = []
  const rawTris: [number, number, number][] = []
  const cornerNormals: ([number, number, number] | null)[] = []

  for (const geo of geometries) {
    const posAttr = geo.getAttribute('position')
    if (!posAttr) continue
    const normAttr = geo.getAttribute('normal')
    if (!normAttr) hasVertexNormals = false
    const base = positions.length
    vertexCount += posAttr.count
    for (let i = 0; i < posAttr.count; i++) {
      const p: [number, number, number] = [posAttr.getX(i), posAttr.getY(i), posAttr.getZ(i)]
      positions.push(p)
      for (let axis = 0; axis < 3; axis++) {
        min[axis] = Math.min(min[axis], p[axis])
        max[axis] = Math.max(max[axis], p[axis])
      }
      if (normAttr) {
        const nx = normAttr.getX(i)
        const ny = normAttr.getY(i)
        const nz = normAttr.getZ(i)
        const len = Math.hypot(nx, ny, nz)
        if (!Number.isFinite(len) || Math.abs(len - 1) > 0.05) {
          invalidNormalCount++
          cornerNormals.push(null)
        } else {
          cornerNormals.push([nx / len, ny / len, nz / len])
        }
      } else {
        cornerNormals.push(null)
      }
    }
    const idx = geo.index
    const count = idx ? idx.count : posAttr.count
    for (let t = 0; t + 2 < count; t += 3) {
      const i0 = base + (idx ? idx.getX(t) : t)
      const i1 = base + (idx ? idx.getX(t + 1) : t + 1)
      const i2 = base + (idx ? idx.getX(t + 2) : t + 2)
      rawTris.push([i0, i1, i2])
      faceCount++
    }
  }

  if (vertexCount === 0) {
    min[0] = min[1] = min[2] = 0
    max[0] = max[1] = max[2] = 0
  }
  const dimensions: [number, number, number] = [
    Math.max(0, max[0] - min[0]),
    Math.max(0, max[1] - min[1]),
    Math.max(0, max[2] - min[2]),
  ]
  const diag = Math.hypot(...dimensions)
  const eps = Math.max(diag * 1e-6, 1e-8)

  const weldMap = new Map<string, number>()
  const cornerToWeld = new Int32Array(positions.length)
  const weldPos: [number, number, number][] = []
  for (let i = 0; i < positions.length; i++) {
    const p = positions[i]
    const key = `${Math.round(p[0] / eps)}:${Math.round(p[1] / eps)}:${Math.round(p[2] / eps)}`
    let id = weldMap.get(key)
    if (id === undefined) {
      id = weldPos.length
      weldPos.push(p)
      weldMap.set(key, id)
    }
    cornerToWeld[i] = id
  }

  let flippedAgainstFace = 0
  const validTris: [number, number, number][] = []
  for (const [c0, c1, c2] of rawTris) {
    const w0 = cornerToWeld[c0]
    const w1 = cornerToWeld[c1]
    const w2 = cornerToWeld[c2]
    const p0 = positions[c0]
    const p1 = positions[c1]
    const p2 = positions[c2]
    const ax = p1[0] - p0[0], ay = p1[1] - p0[1], az = p1[2] - p0[2]
    const bx = p2[0] - p0[0], by = p2[1] - p0[1], bz = p2[2] - p0[2]
    const cx = ay * bz - az * by
    const cy = az * bx - ax * bz
    const cz = ax * by - ay * bx
    const len = Math.hypot(cx, cy, cz)
    const area = 0.5 * len
    if (w0 === w1 || w1 === w2 || w2 === w0 || !Number.isFinite(area) || area <= DEGENERATE_AREA_THRESHOLD) {
      degenerateFaces++
      continue
    }
    if (hasVertexNormals && len > 1e-15) {
      const fnx = cx / len, fny = cy / len, fnz = cz / len
      for (const c of [c0, c1, c2]) {
        const vn = cornerNormals[c]
        if (vn && vn[0] * fnx + vn[1] * fny + vn[2] * fnz < -0.1) {
          flippedAgainstFace++
        }
      }
    }
    validTris.push([w0, w1, w2])
  }

  const topologyMeasured = faceCount > 0 && faceCount <= MAX_BROWSER_TOPOLOGY_FACES
  let connectedComponents: number | null = null
  let boundaryEdges: number | null = null
  let nonManifoldEdges: number | null = null
  let nonManifoldVertices: number | null = null
  let manifold: boolean | null = null
  let watertight: boolean | null = null
  let consistentWinding: boolean | null = null
  let outwardOriented: boolean | null = null

  if (topologyMeasured) {
    const uf = new DisjointSet(weldPos.length)
    const activeVerts = new Set<number>()
    const edges = new Map<string, [number, number]>()
    const vertFaces: number[][] = Array.from({ length: weldPos.length }, () => [])
    let signedVolume = 0

    for (let f = 0; f < validTris.length; f++) {
      const [w0, w1, w2] = validTris[f]
      activeVerts.add(w0); activeVerts.add(w1); activeVerts.add(w2)
      uf.union(w0, w1); uf.union(w1, w2)
      vertFaces[w0].push(f); vertFaces[w1].push(f); vertFaces[w2].push(f)
      const pairs: [number, number][] = [[w0, w1], [w1, w2], [w2, w0]]
      for (const [a, b] of pairs) {
        const fwd = a < b
        const key = fwd ? `${a}:${b}` : `${b}:${a}`
        const counts = edges.get(key) ?? [0, 0]
        if (fwd) counts[0]++
        else counts[1]++
        edges.set(key, counts)
      }
      const p0 = weldPos[w0], p1 = weldPos[w1], p2 = weldPos[w2]
      signedVolume += (
        p0[0] * (p1[1] * p2[2] - p1[2] * p2[1]) +
        p0[1] * (p1[2] * p2[0] - p1[0] * p2[2]) +
        p0[2] * (p1[0] * p2[1] - p1[1] * p2[0])
      ) / 6
    }

    const roots = new Set<number>()
    for (const v of activeVerts) roots.add(uf.find(v))
    connectedComponents = roots.size

    let bEdges = 0
    let nmEdges = 0
    let windingOk = true
    for (const [fwd, rev] of edges.values()) {
      const tot = fwd + rev
      if (tot === 1) bEdges++
      else if (tot === 2) {
        if (fwd !== 1 || rev !== 1) windingOk = false
      } else if (tot > 2) nmEdges++
    }

    let nmVerts = 0
    for (let v = 0; v < vertFaces.length; v++) {
      const facesAtV = vertFaces[v]
      if (facesAtV.length <= 1) continue
      const localUf = new DisjointSet(facesAtV.length)
      const neighborMap = new Map<number, number[]>()
      for (let li = 0; li < facesAtV.length; li++) {
        const tri = validTris[facesAtV[li]]
        for (const ov of tri) {
          if (ov !== v) {
            const list = neighborMap.get(ov) ?? []
            list.push(li)
            neighborMap.set(ov, list)
          }
        }
      }
      for (const sharing of neighborMap.values()) {
        if (sharing.length === 2) localUf.union(sharing[0], sharing[1])
      }
      const r0 = localUf.find(0)
      if (facesAtV.some((_, i) => localUf.find(i) !== r0)) nmVerts++
    }

    boundaryEdges = bEdges
    nonManifoldEdges = nmEdges
    nonManifoldVertices = nmVerts
    manifold = nmEdges === 0 && nmVerts === 0 && validTris.length > 0
    watertight = bEdges === 0 && nmEdges === 0 && degenerateFaces === 0 && validTris.length > 0
    consistentWinding = validTris.length > 0 ? windingOk : null
    outwardOriented = watertight && windingOk ? signedVolume > 0 : null
  }

  const normalsStatus: NormalsStatus = !hasVertexNormals
    ? 'missing'
    : !topologyMeasured
    ? (invalidNormalCount > 0 ? 'non_unit' : 'unknown')
    : outwardOriented === false
    ? 'inverted'
    : consistentWinding === false || (faceCount > 0 && flippedAgainstFace > faceCount / 2)
    ? 'mixed_winding'
    : invalidNormalCount > 0
    ? 'non_unit'
    : 'valid'

  const normalsDetail =
    normalsStatus === 'valid'
      ? outwardOriented === true
        ? 'Vertex normals are unit-length and closed-shell winding points outward.'
        : 'Vertex normals are unit-length; outward shell orientation is unknown on open surfaces.'
      : normalsStatus === 'missing'
      ? 'Mesh omits explicit vertex normals.'
      : normalsStatus === 'non_unit'
      ? `${invalidNormalCount} vertex normal(s) are non-unit or invalid.`
      : normalsStatus === 'inverted'
      ? 'Closed mesh winding points inward (negative signed volume).'
      : normalsStatus === 'mixed_winding'
      ? 'Adjacent triangles have inconsistent winding.'
      : 'Topology limit exceeded; normal winding consistency is unknown.'

  const checks: MeshHealthCheck[] = [
    {
      id: 'degenerate_faces',
      label: 'Degenerate faces',
      status: degenerateFaces === 0 ? 'pass' : 'warn',
      value: String(degenerateFaces),
      detail: degenerateFaces === 0 ? 'No zero-area or collapsed triangles detected.' : `${degenerateFaces} zero-area or collapsed triangle(s) detected.`,
    },
    connectedComponents !== null
      ? {
          id: 'components',
          label: 'Connected components',
          status: connectedComponents === 1 ? 'pass' : 'warn',
          value: String(connectedComponents),
          detail: connectedComponents === 1 ? 'Single continuous mesh shell.' : `${connectedComponents} disconnected parts found.`,
        }
      : {
          id: 'components',
          label: 'Connected components',
          status: 'unknown',
          value: 'Unknown',
          detail: 'Topology analysis skipped for dense or empty mesh.',
        },
    boundaryEdges !== null
      ? {
          id: 'boundary_edges',
          label: 'Boundary edges',
          status: boundaryEdges === 0 ? 'pass' : 'warn',
          value: String(boundaryEdges),
          detail: boundaryEdges === 0 ? 'No open boundary edges detected.' : `${boundaryEdges} open boundary edge(s) detected.`,
        }
      : {
          id: 'boundary_edges',
          label: 'Boundary edges',
          status: 'unknown',
          value: 'Unknown',
          detail: 'Boundary edges were not measured.',
        },
    manifold !== null
      ? {
          id: 'manifold',
          label: 'Manifold topology',
          status: manifold ? 'pass' : 'warn',
          value: manifold ? 'Manifold' : `${nonManifoldEdges ?? 0} edges · ${nonManifoldVertices ?? 0} vertices`,
          detail: manifold ? 'Every interior edge joins at most two faces without pinch vertices.' : 'Non-manifold edges or pinch vertices detected.',
        }
      : {
          id: 'manifold',
          label: 'Manifold topology',
          status: 'unknown',
          value: 'Unknown',
          detail: 'Manifoldness could not be measured for this mesh.',
        },
    watertight !== null
      ? {
          id: 'watertight',
          label: 'Watertight shell',
          status: watertight ? 'pass' : 'warn',
          value: watertight ? 'Closed' : 'Open / non-watertight',
          detail: watertight ? 'Zero boundary edges, non-manifold edges, and degenerate faces.' : 'Mesh has open holes, non-manifold edges, or degenerate faces.',
        }
      : {
          id: 'watertight',
          label: 'Watertight shell',
          status: 'unknown',
          value: 'Unknown',
          detail: 'Watertight status was not measured.',
        },
    {
      id: 'normals',
      label: 'Normals & winding',
      status: (normalsStatus === 'valid' ? 'pass' : normalsStatus === 'inverted' ? 'fail' : normalsStatus === 'unknown' ? 'unknown' : 'warn') as HealthCheckStatus,
      value: normalsStatus === 'valid' ? (outwardOriented === true ? 'Valid (outward)' : 'Unit normals (open shell)') : normalsStatus,
      detail: normalsDetail,
    },
    outwardOriented !== null
      ? {
          id: 'outward_orientation',
          label: 'Outward orientation',
          status: outwardOriented ? 'pass' : 'fail',
          value: outwardOriented ? 'Outward' : 'Inward (inverted)',
          detail: outwardOriented ? 'Closed mesh signed volume is positive.' : 'Closed mesh signed volume is negative.',
        }
      : {
          id: 'outward_orientation',
          label: 'Outward orientation',
          status: 'unknown',
          value: 'Unknown',
          detail: 'Outward orientation cannot be proven on open, non-manifold, or unmeasured surfaces.',
        },
    {
      id: 'self_intersections',
      label: 'Self-intersections',
      status: 'unknown',
      value: 'Unknown',
      detail: 'Triangle self-intersection checks are not performed locally; verify in Blender or your slicer.',
    },
  ]

  const warnings: ValidationWarning[] = []
  if (degenerateFaces > 0) warnings.push({ code: 'DEGENERATE_FACES', message: `Mesh contains ${degenerateFaces} degenerate triangle(s).` })
  if (connectedComponents !== null && connectedComponents > 1) warnings.push({ code: 'MULTIPLE_COMPONENTS', message: `Mesh has ${connectedComponents} disconnected components.` })
  if (boundaryEdges !== null && boundaryEdges > 0) warnings.push({ code: 'OPEN_BOUNDARY_EDGES', message: `Mesh has ${boundaryEdges} open boundary edge(s).` })
  if (manifold === false) warnings.push({ code: 'NON_MANIFOLD_TOPOLOGY', message: 'Mesh contains non-manifold edges or pinch vertices.' })

  return {
    vertexCount,
    faceCount,
    bounds: { min, max },
    dimensions,
    coordinateSystem,
    unit: 'meters',
    degenerateFaces,
    connectedComponents,
    boundaryEdges,
    nonManifoldEdges,
    nonManifoldVertices,
    manifold,
    watertight,
    normals: {
      status: normalsStatus,
      hasVertexNormals,
      invalidNormalCount: hasVertexNormals ? invalidNormalCount : null,
      flippedAgainstFaceCount: hasVertexNormals ? flippedAgainstFace : null,
      consistentWinding,
      outwardOriented,
      detail: normalsDetail,
    },
    checks,
    warnings,
    topologyMeasured,
  }
}

export function inspectImportedAssetHealth(
  imported: ImportedAsset,
  coordinateSystem = 'glTF Y-up',
): MeshHealthReport {
  return inspectGeometriesHealth(
    imported.parts.map((part) => part.geometry),
    coordinateSystem,
  )
}

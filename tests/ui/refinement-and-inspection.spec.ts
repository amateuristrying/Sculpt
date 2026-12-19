import { test, expect } from '@playwright/test'
import { approveMask, fixtureGlb, imageFixture, nativeBridge } from './helpers'

test.describe('Mesh refinement, textures, and health inspection', () => {
  test('saved asset can be refined, reopened after reload, and exported without another generation', async ({ page }) => {
    const errors: string[] = []; page.on('pageerror', error => errors.push(error.message))
    await nativeBridge(page, true); await page.goto('/')
    await page.getByRole('button', { name: 'Open Sculpt', exact: true }).click()
    await page.locator('input[type=file]').setInputFiles(await imageFixture(page))
    await approveMask(page)
    await page.getByRole('button', { name: 'Generate 3D', exact: true }).click()
    await expect(page.locator('.viewport-title-tag')).toHaveText('RECONSTRUCTED')
    await expect(page.getByRole('button', { name: 'Generate again', exact: true })).toBeEnabled()
    const original = await page.evaluate(() => (window as any).__sculptTest.saved.jobs[0].id)

    // This fixture makes the normal CI exercise all rendering modes without weights.
    const pixels = new Set<string>()
    for (const mode of ['Material', 'Wireframe', 'Points', 'Technical']) {
      await page.getByRole('group', { name: 'Visualization mode' }).getByRole('button', { name: mode, exact: true }).click()
      await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))))
      pixels.add(await page.locator('canvas').evaluate((canvas: HTMLCanvasElement) => canvas.toDataURL()))
    }
    expect(pixels.size).toBe(4)
    await page.getByLabel('Extraction resolution').selectOption('256')
    await page.getByLabel('Surface density').fill('20')
    await page.getByLabel('Smoothing iterations').fill('3')
    await page.getByLabel('Remove tiny fragments').check()
    await page.getByRole('button', { name: 'Apply refinement' }).click()
    await expect(page.getByText('Refined version saved', { exact: true })).toBeVisible()
    const saved = await page.evaluate(() => (window as any).__sculptTest.saved)
    expect(saved.jobs).toHaveLength(2)
    expect(saved.jobs[1].id).toBe(original)
    expect(saved.jobs[0].request).toMatchObject({ parentAssetId: original, refinement: { resolution: 256, densityThreshold: 20, smoothingIterations: 3, removeSmallComponents: true } })
    await expect(page.getByLabel('Extraction resolution')).toHaveValue('256')
    await expect(page.getByRole('button', { name: 'Generate again', exact: true })).toBeEnabled()
    await page.screenshot({ path: 'test-results/refine-unlimited.png', fullPage: true })

    await page.reload()
    await expect(page.getByRole('button', { name: /Local library/ })).toBeVisible()
    await page.getByRole('button', { name: /Local library/ }).click()
    await expect(page.getByRole('button', { name: 'Open tetrahedron.png', exact: true })).toHaveCount(2)
    // Reopen the original: refinement must not replace or remove it.
    await page.getByRole('button', { name: 'Open tetrahedron.png', exact: true }).last().click()
    await expect(page.locator('.viewport-title-tag')).toHaveText('RECONSTRUCTED')
    await page.getByRole('button', { name: 'Export', exact: true }).last().click()
    await page.getByRole('button', { name: 'Export GLB', exact: true }).click()
    const state = await page.evaluate(() => (window as any).__sculptTest)
    expect(state.exported).toEqual(fixtureGlb())
    expect(state.calls.findLast((call: any) => call.command === 'save_generated_glb').args).toMatchObject({ assetId: original })
    expect(state.calls.some((call: any) => call.command === 'generate_asset' || call.command === 'save_glb')).toBe(false)
    expect(errors).toEqual([])
    await page.getByRole('button', { name: 'Export', exact: true }).last().click()
    await page.getByRole('button', { name: 'STL Geometry for printing' }).click()
    await page.getByLabel('Object height (mm)').fill('0')
    await expect(page.getByRole('button', { name: 'Export STL', exact: true })).toBeDisabled()
    await page.getByLabel('Object height (mm)').fill('120')
    await page.evaluate(() => { (window as any).__sculptTest.cancelExport = true })
    await page.getByRole('button', { name: 'Export STL', exact: true }).click()
    await expect(page.getByRole('button', { name: 'Export STL', exact: true })).toBeEnabled()
    await page.screenshot({ path: 'test-results/export-stl.png' })
    await page.evaluate(() => { (window as any).__sculptTest.cancelExport = false })
    await page.getByRole('button', { name: 'Export STL', exact: true }).click()
    await expect(page.getByLabel('Object height (mm)')).toHaveCount(0)
    const exported = await page.evaluate(() => (window as any).__sculptTest.calls.findLast((call: any) => call.command === 'save_generated_stl'))
    expect(exported.args).toEqual({ assetId: original, defaultName: 'tetrahedron.stl', heightMm: 120 })
  })

  test('failed and cancelled refinements preserve the saved asset and can be retried', async ({ page }) => {
    await nativeBridge(page, true); await page.goto('/')
    await page.getByRole('button', { name: 'Open Sculpt', exact: true }).click()
    await page.locator('input[type=file]').setInputFiles(await imageFixture(page))
    await approveMask(page)
    await page.getByRole('button', { name: 'Generate 3D', exact: true }).click()
    await expect(page.locator('.viewport-title-tag')).toHaveText('RECONSTRUCTED')
    const original = await page.evaluate(() => (window as any).__sculptTest.saved.jobs[0].id)
    await page.evaluate(() => { (window as any).__sculptTest.refinementError = 'The refinement cache is damaged.' })
    await page.getByRole('button', { name: 'Apply refinement' }).click()
    await expect(page.getByRole('alert')).toContainText('cache is damaged')
    await expect(page.locator('.viewport-title-tag')).toHaveText('RECONSTRUCTED')
    await page.evaluate(() => { Object.assign((window as any).__sculptTest, { refinementError: null, holdRefinement: true }) })
    await page.getByRole('button', { name: 'Apply refinement' }).click()
    await expect(page.getByText('Refining saved geometry', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: 'Cancel', exact: true }).click()
    await expect(page.getByRole('button', { name: 'Apply refinement' })).toBeEnabled()
    expect(await page.evaluate(() => (window as any).__sculptTest.saved.jobs.map((job: any) => job.id))).toEqual([original])
    await page.evaluate(() => { (window as any).__sculptTest.holdRefinement = false })
    await page.getByRole('button', { name: 'Apply refinement' }).click()
    await expect(page.getByText('Refined version saved', { exact: true })).toBeVisible()
    expect(await page.evaluate(() => (window as any).__sculptTest.saved.jobs.length)).toBe(2)
  })

  test('baked texture controls send the selected settings without new image inference', async ({ page }) => {
    await nativeBridge(page, true); await page.goto('/')
    await page.getByRole('button', { name: 'Open Sculpt', exact: true }).click()
    await page.locator('input[type=file]').setInputFiles(await imageFixture(page))
    await approveMask(page)
    await page.getByRole('button', { name: 'Generate 3D', exact: true }).click()
    await expect(page.locator('.viewport-title-tag')).toHaveText('RECONSTRUCTED')
    await page.getByLabel('Texture output').selectOption('1k')
    await expect(page.getByLabel('Target faces')).toHaveValue('')
    await page.getByLabel('Target faces').selectOption('10000')
    await page.getByRole('button', { name: 'Apply refinement' }).click()
    await expect(page.getByText('Refined version saved', { exact: true })).toBeVisible()
    const calls = await page.evaluate(() => (window as any).__sculptTest.calls)
    expect(calls.findLast((call: any) => call.command === 'refine_asset').args.settings).toMatchObject({ textureResolution: '1k', targetFaceCount: 10000 })
    expect(calls.filter((call: any) => call.command === 'generate_asset')).toHaveLength(1)
    await page.getByLabel('Texture output').selectOption('vertex')
    await expect(page.getByLabel('Target faces')).toBeVisible()
  })

  test('non-destructive refinement preview displays trade-offs, preserves parent version, and inspector shows mesh health with unknown checks', async ({ page }) => {
    await nativeBridge(page, true)
    await page.goto('/')
    await page.getByRole('button', { name: 'Open Sculpt', exact: true }).click()
    await page.locator('input[type=file]').setInputFiles(await imageFixture(page))
    await approveMask(page)
    await page.getByRole('button', { name: 'Generate 3D', exact: true }).click()
    await expect(page.locator('.viewport-title-tag')).toHaveText('RECONSTRUCTED')
    const parentId = await page.evaluate(() => (window as any).__sculptTest.saved.jobs[0].id)

    // Open Inspector via Asset Details shortcut and verify Mesh Health + Unknown self-intersections
    await page.getByRole('button', { name: 'Inspect mesh health' }).click()
    const healthSection = page.getByRole('region', { name: 'Mesh health' })
    await expect(healthSection).toBeVisible()
    await expect(healthSection).toContainText('Degenerate faces')
    await expect(healthSection).toContainText('Connected components')
    await expect(healthSection).toContainText('Boundary edges')
    await expect(healthSection).toContainText('Manifold topology')
    await expect(healthSection).toContainText('Self-intersections')
    await expect(healthSection).toContainText('Unknown')

    // Switch back to Sculpt stack, configure smoothing, fragment cleanup, decimation, scale/orientation, and normals fix
    await page.getByRole('button', { name: /Sculpt stack/ }).click()
    await page.getByLabel('Smoothing iterations').fill('4')
    await page.getByLabel('Remove tiny fragments').check()
    await page.getByLabel('Target faces').selectOption('5000')
    await page.locator('.refine-transform-details summary', { hasText: 'Scale, orientation & normals' }).click()
    await page.getByLabel(/Scale multiplier/).fill('2')
    await page.getByLabel('Up-axis orientation').selectOption('y_to_z')
    await page.getByLabel('Rotate Y (°)').fill('90')
    await page.getByLabel('Center XZ and rest base on floor').check()
    await page.getByLabel('Fix normals & strip degenerate faces').check()

    // Live trade-offs must be visible before preview/apply
    const tradeoffs = page.getByLabel('Refinement trade-offs')
    await expect(tradeoffs).toContainText('Smoothing (4 iterations)')
    await expect(tradeoffs).toContainText('Tiny fragment removal')
    await expect(tradeoffs).toContainText('Face reduction')
    await expect(tradeoffs).toContainText('Geometry transform & normals')

    // Preview changes without creating a job or mutating parent
    await page.getByRole('button', { name: 'Preview changes' }).click()
    await expect(page.locator('.viewport-title-tag')).toHaveText('PREVIEW')
    const previewBox = page.getByRole('region', { name: 'Refinement preview comparison' })
    await expect(previewBox).toContainText('Preview active · Parent preserved')
    await expect(previewBox).toContainText('mixed_winding → valid')
    expect(await page.evaluate(() => (window as any).__sculptTest.saved.jobs.length)).toBe(1)

    // Reset preview snaps back to parent
    await page.getByRole('button', { name: 'Reset preview' }).click()
    await expect(page.locator('.viewport-title-tag')).toHaveText('RECONSTRUCTED')

    // Apply refinement creates a child version while preserving parent
    await page.getByRole('button', { name: 'Apply refinement' }).click()
    await expect(page.getByText('Refined version saved', { exact: true })).toBeVisible()
    const jobs = await page.evaluate(() => (window as any).__sculptTest.saved.jobs)
    expect(jobs).toHaveLength(2)
    expect(jobs[1].id).toBe(parentId)
    expect(jobs[0].request.parentAssetId).toBe(parentId)
    expect(jobs[0].request.refinement).toMatchObject({
      smoothingIterations: 4,
      removeSmallComponents: true,
      targetFaceCount: 5000,
      scaleFactor: 2,
      upAxis: 'y_to_z',
      rotationDeg: [0, 90, 0],
      centerOnFloor: true,
      fixNormals: true,
    })
  })
})

import { test, expect } from '@playwright/test'
import { approveMask, imageFixture, nativeBridge } from './helpers'

test.describe('Export, local library, and diagnostics', () => {
  test('export panel shows truthful GLB material channels, OBJ+MTL+texture sidecars, and STL units/up-axis/unknowns', async ({ page }) => {
    await nativeBridge(page, true)
    await page.goto('/')
    await page.getByRole('button', { name: 'Open Sculpt', exact: true }).click()
    await page.locator('input[type=file]').setInputFiles(await imageFixture(page, 'ceramic-mug.png'))
    await approveMask(page)
    await page.getByRole('button', { name: 'Generate 3D', exact: true }).click()
    await expect(page.locator('.viewport-title-tag')).toHaveText('RECONSTRUCTED')
    const assetId = await page.evaluate(() => (window as any).__sculptTest.saved.jobs[0].id)

    // Open Export modal and inspect GLB material truth (not claiming full PBR)
    await page.getByRole('button', { name: 'Export', exact: true }).last().click()
    const dialog = page.getByRole('dialog')
    await expect(dialog).toContainText('Colour texture (not full PBR)')
    await expect(dialog).toContainText('Missing for full PBR: normal map, roughness map, metallic map')
    await expect(dialog).toContainText('Self-intersections: Unknown')
    await expect(dialog).toContainText('Slicer printability: Unknown')

    // Switch to OBJ and verify MTL + texture sidecars preview + scale/up-axis dispatch
    await page.getByRole('button', { name: /OBJ/ }).click()
    await expect(dialog).toContainText('ceramic-mug.mtl')
    await expect(dialog).toContainText('ceramic-mug_m0_baseColor.png')
    await dialog.getByLabel('Scale factor').fill('2')
    await dialog.getByLabel('Up-axis', { exact: true }).selectOption('z_up')
    await dialog.getByRole('button', { name: 'Export OBJ', exact: true }).click()
    await expect(page.getByText(/OBJ exported/)).toBeVisible()
    const objCall = await page.evaluate(() => (window as any).__sculptTest.calls.findLast((call: any) => call.command === 'save_generated_obj'))
    expect(objCall.args).toEqual({
      assetId,
      defaultName: 'ceramic-mug.obj',
      options: { scaleFactor: 2, upAxis: 'z_up' },
    })

    // Switch to STL and verify geometry-only notice, units (cm), and up-axis selection
    await page.getByRole('button', { name: 'Export', exact: true }).last().click()
    await dialog.getByRole('button', { name: 'STL Geometry for printing' }).click()
    await expect(dialog).toContainText('Geometry only (no materials or colours)')
    await expect(dialog).toContainText('STL contains geometry only')
    await dialog.getByLabel('Scale unit').selectOption('cm')
    await dialog.getByLabel('Object height (cm)').fill('12')
    await dialog.getByLabel('Up-axis handling').selectOption('keep_z_up')
    await expect(dialog).toContainText('120.0 mm tall')
    await dialog.getByRole('button', { name: 'Export STL', exact: true }).click()
    await expect(page.getByText('STL exported · /test/export.stl')).toBeVisible()
    const stlCall = await page.evaluate(() => (window as any).__sculptTest.calls.findLast((call: any) => call.command === 'save_generated_stl'))
    expect(stlCall.args).toEqual({
      assetId,
      defaultName: 'ceramic-mug.stl',
      heightMm: 12,
      unit: 'cm',
      upAxis: 'keep_z_up',
    })
  })

  test('library shows version lineage, interrupted-job recovery, integrity verification, backup, and direct export', async ({ page }) => {
    await page.addInitScript(() => {
      const existing = JSON.parse(localStorage.getItem('sculpt-test-library') || '{"jobs":[],"sources":{}}')
      if (!existing.jobs.some((j: any) => j.state === 'interrupted')) {
        existing.sources['interrupted-src'] = {
          asset: { id: 'interrupted-src', name: 'crashed-lamp.png', sha256: 'b'.repeat(64), mimeType: 'image/png', width: 64, height: 64 },
          dataUrl: 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==',
          size: 128,
        }
        existing.jobs.push({
          id: 'interrupted-job-1',
          request: { engineId: 'triposr', sourceId: 'interrupted-src', imageName: 'crashed-lamp.png', geometry: 'balanced', background: 'keep' },
          state: 'interrupted',
          createdAt: String(Date.now() - 5000),
          updatedAt: String(Date.now() - 4000),
          error: 'Sculpt closed before this generation completed. Generate again to retry.',
          asset: null,
        })
        localStorage.setItem('sculpt-test-library', JSON.stringify(existing))
      }
    })
    await nativeBridge(page, true)

    await page.goto('/')
    await page.getByRole('button', { name: 'Open Sculpt', exact: true }).click()
    await page.locator('input[type=file]').setInputFiles(await imageFixture(page, 'vase.png'))
    await approveMask(page)
    await page.getByRole('button', { name: 'Generate 3D', exact: true }).click()
    await expect(page.locator('.viewport-title-tag')).toHaveText('RECONSTRUCTED')
    const parentId = await page.evaluate(() => (window as any).__sculptTest.saved.jobs[0].id)

    // Refine to create v2 child while preserving v1 parent
    await page.getByLabel('Smoothing iterations').fill('2')
    await page.getByRole('button', { name: 'Apply refinement' }).click()
    await expect(page.getByText('Refined version saved', { exact: true })).toBeVisible()
    const childId = await page.evaluate(() => (window as any).__sculptTest.saved.jobs[0].id)
    expect(childId).not.toBe(parentId)

    // Asset Details displays version lineage and allows navigating directly to parent v1
    await expect(page.locator('.asset-metadata')).toContainText('v2 of 2')
    await page.getByRole('button', { name: 'Open parent v1' }).click()
    await expect(page.locator('.asset-metadata')).toContainText('v1 of 2')
    await expect(page.getByRole('button', { name: 'Open child v2' })).toBeVisible()

    // Open Local library modal and check interrupted recovery, lineage, locate/verify/backup, and direct export
    await page.getByRole('button', { name: /Local library/ }).click()
    const dialog = page.getByRole('dialog', { name: 'Your local library.' })
    await expect(dialog).toContainText('1 interrupted job recovered on startup')
    await expect(dialog).toContainText('v2 · Refined from v1')
    await expect(dialog).toContainText('v1 · Base (1 refined)')
    await expect(dialog).toContainText('/test/Sculpt/library')
    await expect(dialog).toContainText('Schema v3')
    await expect(dialog).toContainText('library.v2.bak.json')

    // Verify integrity & create backup
    await dialog.getByRole('button', { name: 'Verify integrity' }).click()
    await expect(dialog).toContainText('All 2 saved assets')
    await dialog.getByRole('button', { name: 'Back up library' }).click()
    await expect(dialog).toContainText('Backup verified (6 files, 6.0 KB)')
    await expect(dialog).toContainText('/test/Backups/Sculpt-library-backup-2026-12-06')
    await dialog.getByRole('button', { name: 'Open library folder' }).click()

    // Filter to Interrupted and verify Retry source restores interrupted source
    await dialog.getByRole('button', { name: /Interrupted \(1\)/ }).click()
    await expect(dialog).toContainText('crashed-lamp.png')
    await dialog.getByRole('button', { name: /All \(/ }).click()

    // Direct Export from Library exports child v2 GLB without reopening into viewport first
    await dialog.getByRole('button', { name: 'Export vase.png' }).first().click()
    await expect(page.getByRole('dialog', { name: 'Ready for the next step.' })).toBeVisible()
    await page.getByRole('button', { name: 'Export GLB', exact: true }).click()
    await expect(page.getByText('GLB exported · /test/export.glb')).toBeVisible()
    const exportCall = await page.evaluate(() => (window as any).__sculptTest.calls.findLast((c: any) => c.command === 'save_generated_glb'))
    expect(exportCall.args.assetId).toBe(childId)

    // Reopen library and retry the interrupted job
    await page.getByRole('button', { name: /Local library/ }).click()
    await page.getByRole('button', { name: 'Retry source crashed-lamp.png', exact: true }).click()
    await expect(page.getByText('Source restored. You can retry generation.')).toBeVisible()
  })

  test('diagnostics modal previews redacted bundle, excludes user content, and links to GitHub Issues without auto-upload', async ({ page }) => {
    await nativeBridge(page, true)

    const outboundRequests: string[] = []
    page.on('request', req => {
      const url = req.url()
      if (!url.startsWith('http://127.0.0.1:1420') && !url.startsWith('http://localhost:1420') && !url.startsWith('data:') && !url.startsWith('blob:')) {
        outboundRequests.push(url)
      }
    })

    await page.goto('/')
    await page.getByRole('button', { name: 'Diagnostics & support' }).click()

    const dialog = page.getByRole('dialog', { name: 'Diagnostics & support.' })
    await expect(dialog).toContainText('zero automatic upload or telemetry')
    await expect(dialog).toContainText('Source images (library/sources/)')
    await expect(dialog).toContainText('User prompts and prompt template text')

    // Inspect log tab preview
    await dialog.getByRole('tab', { name: 'logs/sculpt.log' }).click()
    await expect(dialog.locator('.diag-file-content')).toContainText('<USER_HOME>/Sculpt')
    await expect(dialog.locator('.diag-file-content')).toContainText('<REDACTED>')

    // Add custom redaction term and verify IPC receives it
    await dialog.getByLabel('Additional terms to redact').fill('MyStudioHost')
    await dialog.getByRole('button', { name: 'Add', exact: true }).click()
    await expect(dialog).toContainText('MyStudioHost')

    // Save bundle locally via native command
    await dialog.getByRole('button', { name: 'Save diagnostic bundle (.zip)' }).click()
    await expect(dialog).toContainText('Diagnostic archive saved locally')
    await expect(dialog).toContainText('/test/sculpt-diagnostics-123.zip')

    // GitHub Issues link is external, manual-only, never auto-submits
    const issueLink = dialog.getByRole('link', { name: /Open GitHub Issues/ })
    await expect(issueLink).toHaveAttribute('href', 'https://github.com/amateuristrying/Sculpt/issues/new')
    await expect(issueLink).toHaveAttribute('target', '_blank')

    const exportCalls = await page.evaluate(() => (window as any).__sculptTest.calls.filter((c: any) => c.command === 'export_diagnostic_bundle'))
    expect(exportCalls).toHaveLength(1)
    expect(exportCalls[0].args.options.customRedactions).toContain('MyStudioHost')
    expect(outboundRequests).toEqual([])
  })
})

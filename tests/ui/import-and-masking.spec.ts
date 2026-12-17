import { test, expect } from '@playwright/test'
import { imageFixture, nativeBridge } from './helpers'

test.describe('Image import and foreground masking', () => {
  test('browser photo import cannot be mistaken for AI reconstruction', async ({ page }) => {
    await page.goto('/')
    await page.getByRole('button', { name: 'Open Sculpt' }).click()
    await page.getByRole('button', { name: 'Explore the demo' }).click()
    await expect(page.getByRole('button', { name: 'Generate demo', exact: true })).toBeEnabled()
    const data = await page.evaluate(() => {
      const canvas = document.createElement('canvas'); canvas.width = canvas.height = 64
      const context = canvas.getContext('2d')!; context.fillStyle = '#ffd600'; context.fillRect(0, 0, 64, 64)
      return canvas.toDataURL().split(',')[1]
    })
    await page.locator('input[type=file]').setInputFiles({ name: 'user-photo.png', mimeType: 'image/png', buffer: Buffer.from(data, 'base64') })
    await expect(page.getByText('Desktop app required', { exact: true })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Reconstruction unavailable' })).toBeDisabled()
    await expect(page.locator('.viewport-title-tag')).toHaveText('SAMPLE ASSET')
    await expect(page.getByRole('button', { name: 'Generate demo', exact: true })).toHaveCount(0)
  })

  test('foreground brush corrections are saved with generation and restored from the library', async ({ page }) => {
    await nativeBridge(page, true); await page.goto('/')
    await page.getByRole('button', { name: 'Open Sculpt', exact: true }).click()
    await page.locator('input[type=file]').setInputFiles(await imageFixture(page, 'mask-edit.png'))
    await page.locator('.generate-button').click()
    const dialog = page.getByRole('dialog', { name: 'Keep only your object.' })
    await expect(dialog.getByRole('button', { name: 'Use this mask' })).toBeEnabled()
    const canvas = dialog.locator('canvas')
    const before = await canvas.evaluate((c: HTMLCanvasElement) => c.toDataURL())
    const rect = (await canvas.boundingBox())!
    await canvas.click({ position: { x: rect.width / 4, y: rect.height / 2 } })
    expect(await canvas.evaluate((c: HTMLCanvasElement) => c.toDataURL())).not.toBe(before)
    await dialog.getByRole('button', { name: 'Undo', exact: true }).click()
    expect(await canvas.evaluate((c: HTMLCanvasElement) => c.toDataURL())).toBe(before)
    await canvas.click({ position: { x: rect.width / 4, y: rect.height / 2 } })
    await dialog.getByRole('button', { name: 'Add', exact: true }).click()
    await dialog.getByLabel('Brush size').fill('6')
    await canvas.click({ position: { x: rect.width / 4, y: rect.height / 2 } })
    await dialog.getByRole('button', { name: 'Cutout', exact: true }).click()
    await page.screenshot({ path: 'test-results/mask-editor.png', fullPage: true })
    await dialog.getByRole('button', { name: 'Use this mask' }).click()
    expect(await page.evaluate(() => (window as any).__sculptTest.saved.jobs)).toHaveLength(0)
    await page.getByRole('button', { name: 'Generate 3D', exact: true }).click()
    await expect(page.locator('.viewport-title-tag')).toHaveText('RECONSTRUCTED')
    expect(await page.evaluate(() => (window as any).__sculptTest.saved.jobs[0].request.maskSha256)).toBe('approved-mask')
    await page.reload()
    await expect(page.getByRole('button', { name: /Local library/ })).toBeVisible()
    await page.getByRole('button', { name: /Local library/ }).click()
    await page.getByRole('button', { name: 'Open mask-edit.png', exact: true }).click()
    await expect(page.getByRole('button', { name: /Edit foreground mask/ })).toBeVisible()
    await page.getByRole('button', { name: /Edit foreground mask/ }).click()
    await expect(page.getByRole('dialog', { name: 'Keep only your object.' })).toBeVisible()
    expect(await page.evaluate(() => (window as any).__sculptTest.calls.filter((c: any) => c.command === 'prepare_mask'))).toHaveLength(0)
  })

  test('guided image preparation shows input tips, crop validation, mask versioning, and background preservation', async ({ page }) => {
    await nativeBridge(page, true)
    await page.goto('/')
    await page.getByRole('button', { name: 'Open Sculpt', exact: true }).click()

    // 1. Input tips are visible and actionable before import
    const tips = page.locator('.input-tips')
    await expect(tips).toContainText('Input tips · Good vs. avoid')
    await expect(tips).toContainText('One isolated object')
    await expect(tips).toContainText('Avoid: Avoid cluttered scenes & crops')

    // 2. Import a wide low-res image -> source hash preserved + actionable crop/resolution guidance
    const wideBase64 = await page.evaluate(() => {
      const canvas = document.createElement('canvas')
      canvas.width = 240
      canvas.height = 64
      const ctx = canvas.getContext('2d')!
      ctx.fillStyle = '#304050'
      ctx.fillRect(0, 0, 240, 64)
      ctx.fillStyle = '#e5a93c'
      ctx.fillRect(70, 12, 100, 40)
      return canvas.toDataURL().split(',')[1]
    })
    await page.locator('input[type=file]').setInputFiles({
      name: 'wide-lamp.png',
      mimeType: 'image/png',
      buffer: Buffer.from(wideBase64, 'base64'),
    })

    const validation = page.getByRole('region', { name: 'Source validation checks' })
    await expect(validation).toContainText('Source hash preserved · test-diges')
    await expect(validation).toContainText('Moderate resolution (240 × 64)')
    await expect(validation).toContainText('Extreme aspect ratio (3.75:1)')

    // 3. Prepare segmentation preview, paint edits, save v2, edit again to save v3, and switch versions
    await page.locator('.mask-review-button').click()
    const dialog = page.getByRole('dialog', { name: 'Keep only your object.' })
    await expect(dialog.locator('.mask-meta-strip')).toContainText('Mask v1 · Auto')
    await expect(dialog.locator('.mask-framing-status')).toContainText('Foreground 100.0%')

    const canvas = dialog.locator('canvas')
    const rect = (await canvas.boundingBox())!
    await canvas.click({ position: { x: rect.width * 0.1, y: rect.height * 0.5 } })
    await dialog.getByRole('button', { name: 'Use this mask' }).click()
    await expect(page.locator('.mask-preview-card')).toContainText('Mask v2 · Edited')

    // Open again, erase another corner, save v3, and verify version switcher restores v2
    await page.getByRole('button', { name: /Edit foreground mask \(v2\)/ }).click()
    await expect(dialog.locator('.mask-meta-strip')).toContainText('Mask v2 · Edited')
    await canvas.click({ position: { x: rect.width * 0.9, y: rect.height * 0.5 } })
    await dialog.getByRole('button', { name: 'Use this mask' }).click()
    await expect(page.locator('.mask-preview-card')).toContainText('Mask v3 · Edited')

    const versionSelect = page.getByLabel('Saved mask version')
    await expect(versionSelect).toBeVisible()
    await versionSelect.selectOption('approved-mask')
    await expect(page.locator('.mask-preview-card')).toContainText('Mask v2 · Edited')

    // Generating uses the selected saved mask version without running prepare_mask again
    const prepareCallsBeforeGen = await page.evaluate(() => (window as any).__sculptTest.calls.filter((c: any) => c.command === 'prepare_mask').length)
    await page.getByRole('button', { name: 'Generate 3D', exact: true }).click()
    await expect(page.locator('.viewport-title-tag')).toHaveText('RECONSTRUCTED')
    const prepareCallsAfterGen = await page.evaluate(() => (window as any).__sculptTest.calls.filter((c: any) => c.command === 'prepare_mask').length)
    expect(prepareCallsAfterGen).toBe(prepareCallsBeforeGen)

    // 4. Switching to Keep preserves background without requiring mask review
    await page.getByRole('button', { name: 'Keep', exact: true }).click()
    await expect(page.getByRole('region', { name: 'Segmentation and background status' })).toContainText('Background preserved')
    await page.getByRole('button', { name: 'Generate again', exact: true }).click()
    await expect.poll(() => page.evaluate(() => (window as any).__sculptTest.saved.jobs.length)).toBe(2)
    const latestReq = await page.evaluate(() => (window as any).__sculptTest.saved.jobs[0].request)
    expect(latestReq.background).toBe('keep')
    expect(latestReq.maskSha256).toBeUndefined()
  })
})

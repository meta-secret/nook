import { expect, type Locator } from '@playwright/test'
import { en as enLocale } from '../../tests/fixtures/locales'

export async function checkSetupBack(back: Locator, heading: Locator) {
  await expect(back).toHaveAccessibleName(enLocale.common.back)
  await expect(back.locator('svg')).toBeVisible()
  await expect(back).toHaveCSS('border-radius', '4px')
  await expect(back).toHaveCSS('border-top-width', '2px')
  await expect(back).toHaveCSS('border-top-style', 'dotted')
  await expect(back).toHaveCSS('box-shadow', 'none')
  const rect = await back.boundingBox()
  if (!rect) throw new Error('Missing setup Back button')
  expect(rect.width).toBeGreaterThanOrEqual(44)
  expect(rect.height).toBeGreaterThanOrEqual(44)
  await expect(heading).toHaveRole('heading')
  await expect(heading).toHaveCSS('font-weight', '600')
  await expect(heading).toHaveCSS('text-align', /^(left|start)$/)
  const title = await heading.evaluate((node) => {
    const style = getComputedStyle(node)
    return {
      top: node.getBoundingClientRect().top,
      width: window.innerWidth,
      size: parseFloat(style.fontSize),
      line: parseFloat(style.lineHeight),
    }
  })
  const size = Math.min(28, Math.max(24, 20 + title.width * 0.01))
  expect(title.size).toBeCloseTo(size, 1)
  expect(title.line).toBeCloseTo(size * 1.15, 1)
  expect(title.top - rect.y - rect.height).toBeCloseTo(12, 0)
}

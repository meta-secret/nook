import { expect, type Locator } from '@playwright/test'
import { en as enLocale } from '../../tests/fixtures/locales'

export async function checkSetupBack(back: Locator, heading?: Locator) {
  await expect(back).toHaveAccessibleName(enLocale.common.back)
  await expect(back.locator('svg')).toBeVisible()
  await expect(back).toHaveCSS('border-radius', '4px')
  await expect(back).toHaveCSS('border-top-width', '0px')
  await expect(back).toHaveCSS('box-shadow', 'none')
  const rect = await back.boundingBox()
  if (!rect) throw new Error('Missing setup Back button')
  expect(rect.height).toBeGreaterThanOrEqual(44)
  if (heading) {
    const top = await heading.evaluate(
      (node) => node.getBoundingClientRect().top,
    )
    expect(top).toBeGreaterThanOrEqual(rect.y + rect.height)
    expect(top - rect.y - rect.height).toBeLessThan(48)
  }
}

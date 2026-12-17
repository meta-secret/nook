import { expect, type Page } from '@playwright/test'

export async function expectCompactExtension(page: Page): Promise<void> {
  await expect(page.getByTestId('device-mode-select')).toHaveCount(0)
  await expect(page.getByTestId('device-protection-label-input')).toHaveCount(0)
  await expect(
    page.getByTestId('device-protection-setup-btn'),
  ).toHaveAccessibleDescription(/clearing browser storage/i)
  for (const width of [320, 390]) {
    await page.setViewportSize({ width, height: 720 })
    await expectControlsToFit(page)
  }
}

/** Inspect the rendered controls, including those inside the clipped keytag. */
async function expectControlsToFit(page: Page): Promise<void> {
  await expect(page.getByTestId('device-protection-setup-btn')).toBeVisible()
  const controls = page.locator(
    'button:visible, input:visible, summary:visible',
  )
  const outside = await controls.evaluateAll((elements) =>
    elements
      .filter((element) => {
        const rect = element.getBoundingClientRect()
        const card = element.closest('.device-setup, .side-panel-keytag')
        if (rect.width < 44 || rect.height < 44) return true
        if (!card)
          return (
            rect.left < 0 || rect.right > document.documentElement.clientWidth
          )
        const frame = card.getBoundingClientRect()
        return rect.left < frame.left || rect.right > frame.right
      })
      .map((element) => ({
        tag: element.tagName,
        testId: element.getAttribute('data-testid'),
      })),
  )
  expect(outside).toEqual([])
  expect(
    await page.evaluate(
      () =>
        document.documentElement.scrollWidth <=
        document.documentElement.clientWidth,
    ),
  ).toBe(true)
}

import { expect, type Page } from '@playwright/test'

export async function assertGroupsDoNotOverlap(page: Page, testIds: string[]) {
  const boxes = await Promise.all(
    testIds.map(async (testId) => {
      const locator = page.getByTestId(testId)
      await expect(locator).toBeVisible()
      const box = await locator.boundingBox()
      if (!box) throw new Error(`${testId} should have a layout box`)
      return { testId, box }
    }),
  )
  const viewport = page.viewportSize()
  if (!viewport) throw new Error('The test page must expose a viewport')
  for (const { testId, box } of boxes) {
    expect(box.x, `${testId} starts inside viewport`).toBeGreaterThanOrEqual(0)
    expect(
      box.x + box.width,
      `${testId} stays inside viewport width`,
    ).toBeLessThanOrEqual(viewport.width + 1)
  }
  for (let left = 0; left < boxes.length; left += 1) {
    for (let right = left + 1; right < boxes.length; right += 1) {
      const a = boxes[left]
      const b = boxes[right]
      if (!a) throw new Error(`${testIds[left]} left box was not available.`)
      if (!b) throw new Error(`${testIds[right]} right box was not available.`)
      const overlapsX =
        a.box.x < b.box.x + b.box.width && b.box.x < a.box.x + a.box.width
      const overlapsY =
        a.box.y < b.box.y + b.box.height && b.box.y < a.box.y + a.box.height
      expect(
        overlapsX && overlapsY,
        `${a.testId} should not overlap ${b.testId}`,
      ).toBe(false)
    }
  }
}

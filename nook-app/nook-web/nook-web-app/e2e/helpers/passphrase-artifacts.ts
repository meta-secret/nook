import type { test as playwright } from '@playwright/test'

/** The failure prompt can record a page's accessibility tree as the browser
 * context closes, after test.afterEach. Keep it off through page teardown. */
export function protectPassphraseArtifacts(
  test: Pick<typeof playwright, 'use' | 'beforeAll' | 'afterAll'>,
): void {
  test.use({ trace: 'off', screenshot: 'off', video: 'off' })
  const originalPrompt = process.env.PLAYWRIGHT_NO_COPY_PROMPT
  test.beforeAll(() => {
    process.env.PLAYWRIGHT_NO_COPY_PROMPT = '1'
  })
  test.afterAll(() => {
    if (typeof originalPrompt === 'string')
      process.env.PLAYWRIGHT_NO_COPY_PROMPT = originalPrompt
    else delete process.env.PLAYWRIGHT_NO_COPY_PROMPT
  })
}

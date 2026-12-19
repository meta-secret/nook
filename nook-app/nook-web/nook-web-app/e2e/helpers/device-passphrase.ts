import { expect, type Locator, type Page } from '@playwright/test'

interface DevicePassphraseEntries {
  confirm(field: Locator): Promise<void>
  confirmSpaced(field: Locator): Promise<void>
  mistype(field: Locator): Promise<void>
  /** Whether the display shows these same words again, without reporting them. */
  shownAgain(display: Locator): Promise<boolean>
}

export enum DevicePassphraseAction {
  WebSetup = 'web setup',
  WebUnlock = 'web unlock',
  ExtensionSetup = 'extension setup',
  ExtensionUnlock = 'extension unlock',
}

/** Check a single unnumbered, untranslated code without logging its contents. */
export async function readGeneratedPassphrase(
  display: Locator,
): Promise<string> {
  await expect.poll(() => display.isVisible()).toBe(true)
  const code = await display.evaluate((element) => {
    if (
      element.tagName !== 'CODE' ||
      element.childElementCount ||
      element.getAttribute('translate') !== 'no' ||
      element.getAttribute('dir') !== 'ltr' ||
      element.closest('[role="group"]')?.querySelector('button')
    )
      throw new Error('Expected one plain passphrase without a copy action')
    return element.textContent
  })
  if (!code || !/^[a-z]+(?:-[a-z]+)+$/.test(code))
    throw new Error('Expected hyphenated words')
  return code
}

// Playwright includes fill arguments in its action log.
export async function enterPassphrase(field: Locator, value: string) {
  await expect.poll(() => field.isEditable()).toBe(true)
  await field.evaluate((input, text) => {
    if (!(input instanceof HTMLInputElement))
      throw new Error('Expected a passphrase input')
    input.value = text
    input.dispatchEvent(new Event('input', { bubbles: true }))
  }, value)
}

export async function readDevicePassphrase(
  display: Locator,
): Promise<DevicePassphraseEntries> {
  const code = await readGeneratedPassphrase(display)
  const words = code.split('-')
  expect(words.length).toBe(5)
  return {
    confirm: (field: Locator) => enterPassphrase(field, code),
    confirmSpaced: (field: Locator) => enterPassphrase(field, words.join(' ')),
    shownAgain: async (display: Locator) =>
      (await readGeneratedPassphrase(display)) === code,
    // Change one word, keeping the shape and vocabulary valid.
    mistype: (field: Locator) => {
      const replacement = ['abbey', 'abbot'].find((word) => word !== words[0])
      return enterPassphrase(field, [replacement, ...words.slice(1)].join('-'))
    },
  }
}

// Measure the visible page only while the test is submitting the PIN and
// waiting for the result. Include a stall ending before the next paint.
export async function measureDevicePassphrase(
  page: Page,
  action: DevicePassphraseAction,
  submit: () => Promise<void>,
) {
  const stop = await page.evaluateHandle(() => {
    const start = performance.now()
    let last = start
    let maxGap = 0
    function frame() {
      const now = performance.now()
      maxGap = Math.max(maxGap, now - last)
      last = now
      request = requestAnimationFrame(frame)
    }
    let request = requestAnimationFrame(frame)
    return () => {
      cancelAnimationFrame(request)
      const end = performance.now()
      return {
        elapsedMs: Math.round(end - start),
        maxFrameGapMs: Math.round(Math.max(maxGap, end - last)),
      }
    }
  })
  try {
    await submit()
  } finally {
    try {
      const timing = await stop.evaluate((finish) => finish())
      console.log('[device passphrase]', action, timing)
    } finally {
      await stop.dispose()
    }
  }
}

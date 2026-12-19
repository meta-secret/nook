import { expect, type Locator, type Page } from '@playwright/test'

interface DevicePassphraseEntries {
  confirm(field: Locator): Promise<void>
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

// Playwright includes fill arguments in its action log. Keep generated words
// inside this interaction and report only the word count on failure.
export async function readDevicePassphrase(
  display: Locator,
): Promise<DevicePassphraseEntries> {
  await expect(display).toBeVisible()
  const words = (await display.innerText()).trim().split(/\s+/)
  expect(words.length).toBe(5)
  const enter = async (field: Locator, value: string) => {
    await expect(field).toBeEditable()
    await field.evaluate((input, text) => {
      if (!(input instanceof HTMLInputElement))
        throw new Error('Expected a PIN input')
      input.value = text
      input.dispatchEvent(new Event('input', { bubbles: true }))
    }, value)
  }

  return {
    confirm: (field: Locator) => enter(field, words.join(' ')),
    shownAgain: async (display: Locator) => {
      await expect(display).toBeVisible()
      const shown = (await display.innerText()).trim().split(/\s+/)
      return shown.join(' ') === words.join(' ')
    },
    // Change one word, keeping the shape and vocabulary valid.
    mistype: (field: Locator) => {
      const replacement = ['abbey', 'abbot'].find((word) => word !== words[0])
      return enter(field, [replacement, ...words.slice(1)].join(' '))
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

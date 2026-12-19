import { test, expect, type Page } from './fixtures'
import {
  createFirstRunKey,
  createFirstCloudVault,
  createIsolatedContext,
  ENROLLMENT_UNLOCK_TIMEOUT_MS,
  NOTIFICATION_TIMEOUT_MS,
  listLocalVaultEntries,
  openStoreId,
} from './helpers'
import type { Browser, Locator } from '@playwright/test'
import { createLocalE2eGoogleDriveVaultStub } from './drive-stub'
import { E2E_GOOGLE_ACCOUNT_EMAIL } from './google-identity-stub'
import { en } from '../tests/fixtures/locales'
import { DriveInviteStub } from './drive-invite-stub'
import { protectPassphraseArtifacts } from './helpers/passphrase-artifacts'

protectPassphraseArtifacts(test)

const wait = { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS }

// A failed Playwright locator matcher can attach an independent accessibility
// snapshot of the entire document. Match only booleans and counts here.
async function expectFocused(locator: Locator) {
  await expect
    .poll(() => locator.evaluate((node) => node === document.activeElement))
    .toBe(true)
}

async function expectAbsent(locator: Locator) {
  await expect.poll(() => locator.count()).toBe(0)
}

async function expectSecrets(page: Page) {
  const tab = page.getByTestId('mobile-tab-secrets')
  await expect
    .poll(async () => (await tab.getAttribute('aria-current')) === 'page', wait)
    .toBe(true)
}

enum Entry {
  Paste = 'hyphenated paste',
  Type = 'spaced typing',
}

async function inviteCode(display: Locator) {
  await expect.poll(() => display.isVisible(), wait).toBe(true)
  expect(
    await display.evaluate(
      (node) => node.matches('code') && !node.childElementCount,
    ),
  ).toBe(true)
  const code = await display.innerText()
  expect(/^[a-z]+(?:-[a-z]+){4}$/u.test(code)).toBe(true)
  return {
    shownAgain: async () =>
      (await display.isVisible()) && (await display.innerText()) === code,
    confirm: async (field: Locator, entry: Entry) => {
      // Keep the code out of Playwright fill/keyboard action logs. Simulate
      // one paste or individual input events for the legacy spaced form.
      await field.evaluate(
        (node, { code, paste }) => {
          if (!(node instanceof HTMLInputElement) || node.type !== 'password')
            throw new Error('Expected the masked invite input')
          node.focus()
          const parts = paste ? [code] : Array.from(code.replaceAll('-', ' '))
          for (const data of parts) {
            const { selectionStart, selectionEnd } = node
            if (
              typeof selectionStart !== 'number' ||
              typeof selectionEnd !== 'number'
            )
              throw new Error('Expected a text selection')
            node.setRangeText(data, selectionStart, selectionEnd, 'end')
            node.dispatchEvent(
              new InputEvent('input', {
                bubbles: true,
                data,
                inputType: paste ? 'insertFromPaste' : 'insertText',
              }),
            )
          }
        },
        { code, paste: entry === Entry.Paste },
      )
    },
  }
}

function authorizationCount(page: Page) {
  return page.evaluate(
    () => performance.getEntriesByName('e2e-google-token-request').length,
  )
}

for (const entry of Object.values(Entry)) {
  test(`a private Drive invite opens the same vault via ${entry} without a credential in the URL`, async ({
    browser,
  }) => {
    await handOffInvite(browser, entry)
  })
}

async function handOffInvite(browser: Browser, entry: Entry) {
  test.setTimeout(120_000)
  const first = await createIsolatedContext(browser)
  const second = await createIsolatedContext(browser)
  try {
    const sender = await first.newPage()
    const receiver = await second.newPage()
    const shared = createLocalE2eGoogleDriveVaultStub()
    const privateInvites = new DriveInviteStub()
    let browserErrors = 0
    for (const page of [sender, receiver]) {
      // Only aggregate counts. Console payloads might contain invitation details.
      page.on('pageerror', () => {
        browserErrors += 1
      })
      page.on('console', (message) => {
        if (message.type() === 'error') browserErrors += 1
      })
      await shared.install(page, {
        accessToken: 'ya29.e2e-private-drive',
        privateInvites,
      })
      await page.setViewportSize({ width: 390, height: 844 })
    }
    await sender.goto('/app/')
    await createFirstRunKey(sender)
    await sender.getByTestId('setup-start-cloud').click()
    await sender.getByTestId('provider-option-oauth-file').click()
    await createFirstCloudVault(sender, 'Travel vault')
    const issue = sender.getByTestId('drive-add-my-device')
    await expect.poll(() => issue.isEnabled(), wait).toBe(true)
    await issue.click()
    const display = sender.getByTestId('onboard-passphrase-display')
    const invite = await inviteCode(display)
    expect(privateInvites.published).toBe(1)
    await expectAbsent(sender.getByTestId('drive-show-join-steps'))
    const done = sender.getByTestId('add-device-done')
    await expect.poll(() => done.isEnabled(), wait).toBe(true)
    const steps = sender.getByTestId('drive-join-steps')
    await expect.poll(() => steps.isVisible(), wait).toBe(true)
    await expectFocused(sender.getByTestId('drive-join-steps-title'))
    expect(await invite.shownAgain()).toBe(true)
    // Keep generated words off the host clipboard, including on failure.
    const copied = await display.evaluateHandle((element) => {
      const expected = element.textContent
      let matched = false
      Object.defineProperty(navigator.clipboard, 'writeText', {
        configurable: true,
        value: async (value: string) => {
          matched = value === expected
        },
      })
      return () => {
        Reflect.deleteProperty(navigator.clipboard, 'writeText')
        return matched
      }
    })
    await sender.getByTestId('onboard-copy-passphrase-btn').click()
    expect(await copied.evaluate((matches) => matches())).toBe(true)
    await copied.dispose()
    // A loopback address from the sender cannot be used on another device.
    await expectAbsent(sender.getByTestId('drive-copy-join-address'))
    await expectAbsent(sender.getByTestId('drive-join-address'))
    await expectAbsent(sender.getByTestId('onboarding-link-url'))
    await expectAbsent(sender.getByTestId('drive-join-qr'))
    expect(
      (await steps.innerText()).includes(en.add_device.drive_choose_join),
    ).toBe(true)
    expect(
      (
        await sender.getByTestId('onboard-passphrase-guidance').innerText()
      ).includes(E2E_GOOGLE_ACCOUNT_EMAIL),
    ).toBe(true)
    const privateQr = sender.getByTestId('enrollment-qr')
    const showLink = sender.getByTestId('issued-other-ways')
    const replace = sender.getByTestId('onboard-clear-code-btn')
    await expectAbsent(privateQr)
    expect(await showLink.isVisible()).toBe(false)
    expect(await replace.isVisible()).toBe(false)
    const more = sender.getByTestId('drive-invite-more')
    await more.click()
    expect(await replace.isVisible()).toBe(true)
    await expectAbsent(privateQr)
    await showLink.click()
    await expect.poll(() => privateQr.isVisible(), wait).toBe(true)
    await expect
      .poll(() => sender.getByTestId('copy-onboard-link-btn').isVisible())
      .toBe(true)
    await showLink.click()
    await expectAbsent(privateQr)
    await more.click()
    expect(await invite.shownAgain()).toBe(true)
    await sender.getByTestId('setup-back-to-cloud').click()
    const drive = sender.getByTestId('provider-option-oauth-file')
    await expectFocused(drive)
    await drive.click()
    await expect.poll(invite.shownAgain, wait).toBe(true)
    expect(privateInvites.published).toBe(1)
    const original = await openStoreId(sender)
    const exitInvite = async (action: Locator) => {
      await action.click()
      await expectSecrets(sender)
      await expectAbsent(display)
      expect(
        await sender.evaluate(
          () => window.__nookVault?.issuedEnrollment === false,
        ),
      ).toBe(true)
    }
    // The owner can leave immediately or keep the code visible while joining.
    if (entry === Entry.Type) await exitInvite(done)
    expect(privateInvites.trashed).toBe(0)

    const lists = privateInvites.listings
    await receiver.bringToFront()
    await receiver.goto(new URL('/join', sender.url()).href)
    const signIn = receiver.getByTestId('drive-invite-sign-in')
    await expect.poll(() => signIn.isEnabled(), wait).toBe(true)
    expect(new URL(receiver.url()).pathname === '/join').toBe(true)
    const manual = receiver.getByTestId('enrollment-code-input')
    const disclosure = receiver.getByTestId('join-use-link')
    await expect.poll(() => manual.isHidden(), wait).toBe(true)
    await disclosure.click()
    await expect.poll(() => manual.isVisible(), wait).toBe(true)
    await disclosure.click()
    await expect.poll(() => manual.isHidden(), wait).toBe(true)
    expect(await authorizationCount(receiver)).toBe(0)
    expect(privateInvites.listings).toBe(lists)
    const save = receiver.getByTestId('receiver-save-offline')
    const enter = receiver.getByTestId('receiver-open-vault')
    await expectAbsent(save.or(enter))
    await signIn.click()
    const protect = receiver.getByTestId('receiver-protect-device')
    await expect.poll(() => protect.isVisible(), wait).toBe(true)
    expect(await authorizationCount(receiver)).toBe(1)
    expect(privateInvites.listings).toBe(lists + 1)
    expect(privateInvites.downloads).toBe(1)
    const field = receiver.getByTestId('enrollment-password-input')
    await expectAbsent(field)
    await protect.click()
    await receiver.getByTestId('receiver-add-new-device').click()
    await expect.poll(() => field.isEditable(), wait).toBe(true)
    await expectAbsent(save.or(enter))
    expect(
      new URL(receiver.url()).hash.length +
        new URL(receiver.url()).search.length,
    ).toBe(0)
    await invite.confirm(field, entry)
    if (entry === Entry.Paste) {
      expect(await invite.shownAgain()).toBe(true)
      expect(await done.isEnabled()).toBe(true)
    }
    await receiver.getByTestId('submit-enrollment-code-btn').click()
    await expect.poll(() => save.isEnabled(), wait).toBe(true)
    await expectAbsent(enter)
    expect((await listLocalVaultEntries(receiver)).length).toBe(0)
    expect(await authorizationCount(receiver)).toBe(1)
    await save.click()
    await expect.poll(() => enter.isEnabled(), wait).toBe(true)
    expect(
      (await listLocalVaultEntries(receiver)).some(
        (row) => row.store_id === original,
      ),
    ).toBe(true)
    await enter.click()
    await expectSecrets(receiver)
    expect((await openStoreId(receiver)) === original).toBe(true)
    await expect
      .poll(() => [
        privateInvites.listings - lists,
        privateInvites.downloads,
        privateInvites.trashed,
      ])
      .toEqual([2, 2, 1])
    if (entry === Entry.Paste) {
      await sender.bringToFront()
      // Focus and background sync can each observe the signed join first.
      // The completed guide replaces the receipt as soon as that happens.
      await expect
        .poll(
          () =>
            sender.evaluate(() => {
              const snapshot = window.__nookVault?.keyringControl.snapshot
              return Boolean(
                snapshot &&
                snapshot.standing === 'member' &&
                snapshot.deviceCount === 2,
              )
            }),
          { timeout: NOTIFICATION_TIMEOUT_MS },
        )
        .toBe(true)
      const guide = sender.getByTestId('setup-guide')
      const count = guide.getByTestId('setup-device-count')
      await expect
        .poll(
          async () =>
            (await count.innerText()) ===
            en.first_run.guide.devices_linked.replace('{count}', '2'),
        )
        .toBe(true)
      await expectAbsent(display)
      await expectAbsent(done)
      expect(
        await sender.evaluate(
          () => window.__nookVault?.issuedEnrollment === false,
        ),
      ).toBe(true)
      await exitInvite(guide.getByTestId('setup-open-vault'))
      expect(privateInvites.trashed).toBe(1)
    }
    expect(browserErrors).toBe(0)
  } finally {
    await Promise.all([first.close(), second.close()])
  }
}

import { readFile } from 'node:fs/promises'
import { createRequire } from 'node:module'
import { prepareZXingModule, readBarcodes } from 'zxing-wasm/reader'
import type { Locator } from '@playwright/test'
import { expect, test } from './fixtures'
import { createLocalE2eGoogleDriveVaultStub } from './drive-stub'
import {
  createFirstRunKey,
  createIsolatedContext,
  disableVaultIdleLock,
  ENROLLMENT_UNLOCK_TIMEOUT_MS,
  expectIdentityMembers,
  listLocalVaultEntries,
  localizeAppLinkForE2e,
  nameFirstVault,
  openIdentitiesPage,
  openVaultAfterIdentityJoin,
  pickOnboardInviteAccount,
  redeemIdentityEnrollmentCode,
} from './helpers'

// Scan the QR as a phone would see it on a high-density display.
test.use({ deviceScaleFactor: 3 })

async function expectScannableInvitation(
  qr: Locator,
  invitation: string,
): Promise<void> {
  await expect(qr.locator('svg')).toBeVisible()
  const require = createRequire(import.meta.url)
  const reader = await readFile(
    require.resolve('zxing-wasm/reader/zxing_reader.wasm'),
  )
  prepareZXingModule({
    overrides: { wasmBinary: Uint8Array.from(reader).buffer },
  })
  const codes = await readBarcodes(await qr.screenshot(), {
    formats: ['QRCode'],
  })
  expect(codes.length).toBe(1)
  expect(codes[0]?.text === invitation).toBe(true)
}

test('hands the same invitation to a second device and counts it only after joining', async ({
  page: sender,
  context,
  browser,
}, testInfo) => {
  test.setTimeout(180_000)
  const drive = {
    fileName: 'guided-vault.yaml',
    accessToken: 'ya29.e2e_guided',
  }
  const shared = createLocalE2eGoogleDriveVaultStub('', drive.fileName)
  await shared.install(sender, drive)
  await sender.goto('/app/')
  const help = sender.getByRole('button', { name: 'How Nook works' })
  await expect(help).toHaveAttribute('aria-expanded', 'false')
  await help.click()
  await expect(help).toHaveAttribute('aria-expanded', 'true')
  await expect(
    sender.getByText('Your vault is encrypted before it leaves your browser.'),
  ).toBeVisible()
  await help.click()
  await createFirstRunKey(sender)
  const vaultName = 'Travel vault'
  await nameFirstVault(sender, vaultName)
  const guide = sender.getByTestId('setup-guide')
  const options = (service: string) =>
    guide.getByTestId('provider-option-' + service)
  const steps = guide
    .getByRole('list', { name: 'Setup progress' })
    .getByRole('listitem')
  const count = guide.getByTestId('setup-device-count')
  await expect(steps).toHaveCount(3)
  await expect(steps.nth(0)).toContainText('My device is ready')
  await expect(steps.nth(1)).toHaveAttribute('aria-current', 'step')
  await expect(count).toHaveText('1 device linked')
  await disableVaultIdleLock(sender)
  for (const service of ['oauth-file', 'icloud', 'github', 's3']) {
    await expect(options(service)).toBeEnabled()
  }

  const chosen = options('oauth-file')
  await chosen.click()
  await guide.getByTestId('google-sign-in-btn').click()
  await guide.getByTestId('connect-provider-btn').click()
  const prepare = guide.getByTestId('setup-prepare-invite')
  await expect(prepare).toBeEnabled({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  await expect(guide.getByTestId('onboard-enrollment-result')).toHaveCount(0)
  await prepare.click()
  const generate = guide.getByTestId('onboard-device-submit')
  await expect(generate).toBeEnabled({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  await expect(steps.nth(1)).toContainText('Google Drive')
  await expect(steps.nth(2)).toHaveAttribute('aria-current', 'step')
  await pickOnboardInviteAccount(sender)
  await generate.click()
  const result = guide.getByTestId('onboard-enrollment-result')
  await expect(result).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  const passphrase = (
    await result.getByTestId('onboard-passphrase-display').innerText()
  ).trim()
  expect(passphrase.length).toBeGreaterThan(0)
  await expect(steps.nth(2)).toContainText('Link ready')
  await expect(count).toHaveText('1 device linked')

  const back = guide.getByTestId('setup-back-to-cloud')
  await back.click()
  await expect(chosen).toBeFocused()
  await expect(chosen).toHaveAttribute('aria-current', 'true')
  await chosen.press('Escape')
  await expect(back).toBeFocused()
  await expect(result).toBeVisible()

  const copy = result.getByTestId('copy-onboard-link-btn')
  await context.grantPermissions(['clipboard-read', 'clipboard-write'])
  await copy.click()
  const invitation = await sender.evaluate(() => navigator.clipboard.readText())
  expect(invitation.includes('#enroll=')).toBe(true)
  const bytes = Buffer.byteLength(invitation)
  testInfo.annotations.push({
    type: 'issued-url-bytes',
    description: String(bytes),
  })

  await expectScannableInvitation(
    result.getByTestId('enrollment-qr'),
    invitation,
  )
  // Reaffirming the mounted cloud must keep the already issued invitation.
  await back.click()
  await chosen.click()
  await expect(result).toBeVisible()
  await sender.evaluate(() => {
    Object.defineProperty(navigator.clipboard, 'writeText', {
      value: async () => {
        throw new DOMException('Clipboard unavailable', 'NotAllowedError')
      },
    })
  })
  const manual = result.getByTestId('onboarding-link-url')
  await expect(manual).toBeHidden()
  await copy.click()
  await expect(manual).toBeFocused()
  expect(
    await manual.evaluate(
      (field: HTMLInputElement) =>
        field.readOnly &&
        field.selectionStart === 0 &&
        field.selectionEnd === field.value.length,
    ),
  ).toBe(true)
  expect((await manual.inputValue()) === invitation).toBe(true)
  await expect(count).toHaveText('1 device linked')

  const recipient = await createIsolatedContext(browser)
  try {
    const receiver = await recipient.newPage()
    await shared.install(receiver, drive)
    await receiver.goto(localizeAppLinkForE2e(sender, invitation))
    await expect(receiver.getByTestId('join-link-received')).toBeVisible()
    await expect(count).toHaveText('1 device linked')
    await redeemIdentityEnrollmentCode(receiver, passphrase)
    await openVaultAfterIdentityJoin(receiver)
    const [original] = await listLocalVaultEntries(sender)
    expect(original?.label).toBe(vaultName)
    expect(original?.store_id).toBeTruthy()
    await expect
      .poll(
        async () =>
          (await listLocalVaultEntries(receiver)).find(
            (entry) => entry.store_id === original?.store_id,
          )?.label,
      )
      .toBe(vaultName)
    await sender.bringToFront()
    await expect(count).toHaveText('2 devices linked', {
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(steps).toHaveCount(3)
    await expect(steps.nth(2)).toContainText(/joined/i)
    await expect(guide.locator('[aria-current="step"]')).toHaveCount(0)
    await expectIdentityMembers(sender, 2)
    await openIdentitiesPage(sender)
    await expect(count).toHaveText('2 devices linked')
  } finally {
    await recipient.close()
  }
})

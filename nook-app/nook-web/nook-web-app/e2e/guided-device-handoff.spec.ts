import { DiagramLocation } from '../tests/fixtures/diagram-location'
import { en as enLocale, ru as ruLocale } from '../tests/fixtures/locales'
import {
  checkCurrentLocation,
  checkDiagramTitle,
} from './helpers/setup-diagram'
import { readFile } from 'node:fs/promises'
import { createRequire } from 'node:module'
import { prepareZXingModule, readBarcodes } from 'zxing-wasm/reader'
import type { BrowserContext, Locator, Page, Route } from '@playwright/test'
import { expect, test as base } from './fixtures'
import { createLocalE2eGoogleDriveVaultStub } from './drive-stub'
import { E2E_GOOGLE_ACCOUNT_EMAIL } from './google-identity-stub'
import {
  saveApiKeyInVault,
  syncMockPasskey,
  seedStandardDevice,
  createStandardVaultFromKeyring,
  connectInvitedCloud,
  createFirstRunKey,
  createIsolatedContext,
  disableLoginAutoUnlock,
  disableVaultIdleLock,
  ENROLLMENT_UNLOCK_TIMEOUT_MS,
  NOTIFICATION_TIMEOUT_MS,
  ManagePage,
  keepVaultIdleLockDisabled,
  listLocalVaultEntries,
  localizeAppLinkForE2e,
  createFirstLocalVault,
  createFirstCloudVault,
  openCloudSetupFromKeyring,
  openKeyringsPage,
  openManagePage,
  openOpenVaultPanel,
  openVaultAfterKeyringJoin,
  openReturningVaultRoutes,
  readLocalVaultYamlFromIdb,
  reconnectSyncVault,
  revealSecretValue,
  pickOnboardInviteAccount,
  showIssuedEnrollmentLink,
  waitForSyncRemoteVaultState,
  unlockInviteForCloud,
  waitForSecretOnDevice,
  waitForVaultInitialized,
} from './helpers'

const test = base.extend<{ newReceiver: () => Promise<BrowserContext> }>({
  newReceiver: async ({ browser }, use) => {
    const contexts: BrowserContext[] = []
    try {
      await use(async () => {
        const context = await createIsolatedContext(browser)
        contexts.push(context)
        return context
      })
    } finally {
      await Promise.all(contexts.map((context) => context.close()))
    }
  },
})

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
  // Keep the entire symbol clear of the sticky header after copying the link.
  await qr.evaluate((element) =>
    element.scrollIntoView({ block: 'center', behavior: 'instant' }),
  )
  const codes = await readBarcodes(await qr.screenshot(), {
    formats: ['QRCode'],
  })
  expect(codes.length).toBe(1)
  expect(codes[0]?.text === invitation).toBe(true)
}

const linkedDevices = {
  members: 2,
  checklist: '2 of 3 done',
  deviceStep: 'done',
  risks: 0,
}
const restoredDevice = {
  members: 1,
  checklist: '1 of 3 done',
  deviceStep: 'open',
  risks: 1,
}

/** Check the workspace before any manual sync can repair a stale checklist. */
async function expectWorkspaceDevices(
  page: Page,
  expected: typeof linkedDevices,
): Promise<void> {
  await openKeyringsPage(page)
  const toggle = page.getByTestId('keyring-protection-toggle')
  await expect(toggle).toBeEnabled({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  await expect(toggle).toContainText(expected.checklist)
  // The card keeps the checklist as one closed row until it is opened.
  if ((await toggle.getAttribute('aria-expanded')) === 'false') {
    await toggle.click()
  }
  await expect(toggle).toHaveAttribute('aria-expanded', 'true')
  const protection = page.getByTestId('keyring-protection')
  await expect(protection.locator('[data-task="device"]')).toHaveAttribute(
    'data-state',
    expected.deviceStep,
  )
  await expect(protection.getByTestId('keyring-protection-risk')).toHaveCount(
    expected.risks,
  )
  await protection.getByTestId('keyring-protection-close').click()
  await openManagePage(page, ManagePage.Devices)
  await expect(page.getByTestId('vault-member-row')).toHaveCount(
    expected.members,
  )
}

const phoneViewport = { width: 390, height: 844 }

async function expectLinkedPhone(page: Page): Promise<void> {
  // Cloud and device are both complete. The phone has no extension task.
  await expect(page.getByTestId('mobile-shell')).toBeAttached()
  await expect(page.getByTestId('mobile-local-banner')).toHaveCount(0)
  const install = page.getByTestId('vault-extension-install')
  await expect(install).toHaveCount(0)
  await expect(page.getByTestId('keyring-protection-toggle')).toHaveCount(0)
  await expect(page.getByTestId('keyring-protection')).toHaveCount(0)

  // Widen the same workspace to verify the two completed tasks and roster.
  await page.setViewportSize({ width: 1280, height: 844 })
  await openOpenVaultPanel(page)
  await expect(install).toBeVisible()
  await expectWorkspaceDevices(page, linkedDevices)
  await page.setViewportSize(phoneViewport)
}

test('hands the same invitation to a second device and counts it only after joining', async ({
  page: sender,
  context,
  newReceiver,
}, testInfo) => {
  test.setTimeout(180_000)
  const drive = {
    fileName: 'guided-vault.yaml',
    accessToken: 'ya29.e2e_guided',
  }
  const shared = createLocalE2eGoogleDriveVaultStub('', drive.fileName)
  await shared.install(sender, drive)
  await sender.goto('/app/')
  await waitForVaultInitialized(sender)
  await expect(
    sender.getByText('Your vault is encrypted before it leaves your browser.'),
  ).toBeVisible()
  await createFirstRunKey(sender)
  const vaultName = 'Travel vault'
  const guide = sender.getByTestId('setup-guide')
  const options = (service: string) =>
    guide.getByTestId('provider-option-' + service)
  const steps = guide
    .getByRole('list', { name: 'Setup progress' })
    .getByRole('listitem')
  const count = guide.getByTestId('setup-device-count')
  await expect(steps).toHaveCount(3)
  await expect(steps.nth(0)).toHaveAttribute('aria-current', 'step')
  await createFirstLocalVault(sender, vaultName)
  const secret = {
    label: 'Receiver offline check',
    value: 'e2e-offline-secret',
  }
  await saveApiKeyInVault(sender, secret.label, secret.value)
  await openCloudSetupFromKeyring(sender)
  await expect(steps.nth(0)).toContainText('My device is ready')
  await expect(steps.nth(1)).toHaveAttribute('aria-current', 'step')
  const diagram = guide.getByTestId('setup-diagram')
  await checkCurrentLocation(diagram, DiagramLocation.Cloud)
  await expect(guide.getByTestId('setup-local-status')).toHaveText(
    'Vault saved on this device.',
  )
  await expect(count).toHaveCount(0)
  await disableVaultIdleLock(sender)
  for (const service of ['oauth-file', 'icloud', 'github', 's3']) {
    await expect(options(service)).toBeEnabled()
  }

  const chosen = options('oauth-file')
  await chosen.click()
  await expect(guide.getByTestId('guided-inventory-empty')).toBeVisible()
  expect(shared.getSharedFolders()).toHaveLength(0)
  expect(shared.getKeyringEventFileCount()).toBe(0)
  expect(shared.getEventFileCount()).toBe(0)
  await guide.getByTestId('guided-inventory-backup').click()
  const accountPicker = guide.getByTestId('drive-invite-options')
  await expect(accountPicker).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  await expect(accountPicker.locator('details')).toHaveJSProperty('open', false)
  const description =
    E2E_GOOGLE_ACCOUNT_EMAIL + ' ' + enLocale.add_device.drive_replacement
  await expect(
    accountPicker.getByTestId('drive-add-my-device'),
  ).toHaveAccessibleDescription(description)
  // Chromium can omit collapsed details even when the DOM computation includes them.
  const session = await sender.context().newCDPSession(sender)
  try {
    const { root } = await session.send('DOM.getDocument')
    const { nodeId } = await session.send('DOM.querySelector', {
      nodeId: root.nodeId,
      selector: '[data-testid="drive-add-my-device"]',
    })
    const { nodes } = await session.send('Accessibility.getPartialAXTree', {
      nodeId,
      fetchRelatives: false,
    })
    expect(nodes[0]?.description?.value).toBe(description)
  } finally {
    await session.detach()
  }
  await waitForSyncRemoteVaultState(
    shared,
    (snapshot) => snapshot.secretIds.length > 0,
  )
  await expect(guide.getByTestId('onboard-enrollment-result')).toHaveCount(0)
  const generate = guide.getByTestId('onboard-device-submit')
  await expect(generate).toHaveCount(0)
  await expect(guide.getByTestId('onboard-passphrase-input')).toHaveCount(0)
  await expect(steps.nth(1)).toContainText('Google Drive')
  await expect(steps.nth(2)).toHaveAttribute('aria-current', 'step')
  await checkCurrentLocation(diagram, DiagramLocation.Others)
  await pickOnboardInviteAccount(sender)
  await expect(generate).toBeEnabled({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  await expect(
    guide.getByTestId('onboard-customize-passphrase'),
  ).toHaveAttribute('aria-expanded', 'false')
  await expect(guide.getByTestId('onboard-passphrase-input')).toHaveCount(0)
  await generate.click()
  const result = guide.getByTestId('onboard-enrollment-result')
  await expect(result).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  const rows = result.getByTestId(/^invite-row-/)
  await expect(rows.nth(0)).toHaveAttribute(
    'data-testid',
    'invite-row-recipient',
  )
  await expect(rows.nth(1)).toHaveAttribute('data-testid', 'invite-row-link')
  await expect(rows.nth(1)).toHaveAttribute('aria-current', 'step')
  await expect(rows.nth(2)).toHaveAttribute(
    'data-testid',
    'invite-row-passphrase',
  )
  const words = result.getByTestId('onboard-passphrase-display')
  await expect(words).toBeVisible()
  const passphrase = await words.innerText()
  expect(/^[a-z]+(?:-[a-z]+){3}$/.test(passphrase)).toBe(true)
  await expect(steps.nth(2)).toContainText('Link ready')
  await expect(count).toHaveCount(0)

  const back = guide.getByTestId('setup-back-to-cloud')
  await back.click()
  await expect(chosen).toBeFocused()
  await expect(chosen).toHaveAttribute('aria-current', 'true')
  await chosen.press('Escape')
  await expect(back).toBeFocused()
  await expect(result).toBeVisible()
  await expect(words).toBeVisible()
  expect((await words.innerText()) === passphrase).toBe(true)

  const copy = result.getByTestId('copy-onboard-link-btn')
  await context.grantPermissions(['clipboard-read', 'clipboard-write'])
  await result.getByTestId('onboard-copy-passphrase-btn').click()
  await expect
    .poll(
      async () =>
        (await sender.evaluate(() => navigator.clipboard.readText())) ===
        passphrase,
    )
    .toBe(true)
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
  await expect(count).toHaveCount(0)

  const recipient = await newReceiver()
  await test.step('Join the invited device', async () => {
    expect(
      (await recipient.storageState({ indexedDB: true })).origins.length,
    ).toBe(0)
    const receiver = await recipient.newPage()
    await receiver.setViewportSize(phoneViewport)
    // This only installs Google's API and sign-in boundary. Nook receives no
    // preconfigured mount, stored account, vault or device identity.
    await shared.install(receiver, drive)
    await receiver.goto(new URL('/app/', sender.url()).href)
    await openReturningVaultRoutes(receiver)
    await receiver.getByTestId('login-join-keyring-btn').click()
    const receivingProgress = receiver.getByTestId('receiver-steps')
    await expect(
      receivingProgress.locator('[aria-current="step"]'),
    ).toContainText('Connect this device')
    await receiver.getByTestId('enrollment-code-input').fill(invitation)
    await receiver.getByRole('button', { name: 'Open join link' }).click()
    await expect(
      receivingProgress.locator('[aria-current="step"]'),
    ).toContainText('Connect this device')
    await expect(receiver.getByTestId('receiver-connect-cloud')).toHaveCount(0)
    await expect(receiver.getByTestId('receiver-protect-device')).toBeVisible()
    await receiver.getByTestId('join-back').click()
    await expect(receiver.getByTestId('login-join-keyring-btn')).toBeFocused()
    await expect(receiver.getByTestId('returning-vault-routes')).toBeVisible()
    await receiver.goto('about:blank')
    await receiver.goto(localizeAppLinkForE2e(sender, invitation))
    const receiverGuide = receiver.getByTestId('receiver-setup-guide')
    await expect(receiver.getByTestId('welcome-returning')).toHaveCount(0)
    const receivingSteps = receiverGuide.getByTestId('receiver-steps')
    const save = receiver.getByTestId('receiver-save-offline')
    const enter = receiver.getByTestId('receiver-open-vault')
    await expect(receivingSteps).toHaveAttribute('start', '4')
    await expect(receivingSteps.getByRole('listitem')).toHaveCount(2)
    await expect(receivingSteps.locator('[aria-current="step"]')).toContainText(
      'Connect this device',
    )
    expect(
      await receiverGuide.evaluate(
        (node) => node.getBoundingClientRect().right <= window.innerWidth,
      ),
    ).toBe(true)
    await expect(count).toHaveCount(0)
    await keepVaultIdleLockDisabled(receiver)
    await expect(receiver.getByTestId('passkey-auth-overlay')).toBeHidden()
    const protect = receiver.getByTestId('receiver-protect-device')
    await protect.click()
    await expect(
      receiverGuide.getByTestId('device-protection-create-new-choice'),
    ).toBeEnabled()
    await expect(
      receiverGuide.getByTestId('receiver-add-new-device'),
    ).toBeEnabled()
    await expect(
      receiverGuide.getByTestId('device-protection-use-existing-choice'),
    ).toBeVisible()
    await expect(receiver.getByTestId('passkey-auth-overlay')).toHaveCount(0)
    await receiverGuide.getByTestId('receiver-cancel-protection').click()
    await expect(protect).toBeFocused()
    await expect(receiver.getByTestId('enrollment-password-input')).toBeHidden()
    await expect(receiver.getByTestId('receiver-connect-cloud')).toBeHidden()
    await unlockInviteForCloud(receiver, passphrase)
    await expect(receiver.getByTestId('receiver-connect-cloud')).toContainText(
      /Google Drive/i,
    )
    await expect(receiver.getByTestId('receiver-connect-cloud')).toContainText(
      E2E_GOOGLE_ACCOUNT_EMAIL,
    )
    await expect(receiver.getByTestId('join-google-sign-in')).toBeVisible()
    await expect(receivingSteps.locator('[aria-current="step"]')).toContainText(
      'Connect this device',
    )
    await expect(save).toHaveCount(0)
    const instructions = await receiver
      .getByTestId('receiver-connect-cloud')
      .innerText()
    expect(
      instructions.includes(passphrase) ||
        instructions.includes(drive.accessToken),
    ).toBe(false)
    await expect(save).toHaveCount(0)
    await connectInvitedCloud(receiver, save)
    await expect(save).toBeEnabled()
    await expect(receivingSteps.locator('[aria-current="step"]')).toContainText(
      'Sync vault',
    )
    await expect(enter).toHaveCount(0)
    expect((await listLocalVaultEntries(receiver)).length).toBe(0)
    await sender.bringToFront()
    await expect(count).toHaveText('2 devices linked', {
      timeout: NOTIFICATION_TIMEOUT_MS,
    })
    await receiver.bringToFront()
    // An interrupted download cannot complete the offline step; retry it
    // with the same signed grant after the cloud is reachable again.
    const driveRequests = 'https://www.googleapis.com/**'
    const disconnectDrive = (route: Route) =>
      route.abort('internetdisconnected')
    await receiver.route(driveRequests, disconnectDrive)
    await save.click()
    await expect(
      receiver.getByTestId('vault-error').filter({ visible: true }).first(),
    ).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
    await expect(enter).toHaveCount(0)
    expect((await listLocalVaultEntries(receiver)).length).toBe(0)
    await receiver.unroute(driveRequests, disconnectDrive)
    await receiver.getByTestId('receiver-device-name').fill('Travel phone')
    await save.click()
    await expect(enter).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
    await expect(receivingSteps.getByRole('listitem').last()).toContainText(
      'Vault ready',
    )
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
    await enter.click()
    await waitForSecretOnDevice(receiver, secret.label)
    await expectLinkedPhone(receiver)
    const encrypted = await readLocalVaultYamlFromIdb(receiver)
    expect(encrypted.length).toBeGreaterThan(0)
    expect(encrypted.includes(secret.value)).toBe(false)
    // Reload the served application while the original vault's cloud and
    // keyring services are completely unavailable.
    const appOrigin = new URL(receiver.url()).origin
    await receiver.route('**/*', (route) =>
      new URL(route.request().url()).origin === appOrigin
        ? route.fallback()
        : route.abort('internetdisconnected'),
    )
    await receiver.reload()
    await reconnectSyncVault(receiver)
    await expect(
      receiver.getByTestId('secret-row').filter({ hasText: secret.label }),
    ).toBeVisible()
    expect(
      (await revealSecretValue(receiver, secret.label)) === secret.value,
    ).toBe(true)
    await expectLinkedPhone(receiver)
    await sender.bringToFront()
    await expect(count).toHaveText('2 devices linked', {
      timeout: NOTIFICATION_TIMEOUT_MS,
    })
    await expect(steps).toHaveCount(3)
    await expect(steps.nth(2)).toContainText(/joined/i)
    await expect(steps.and(guide.locator('[aria-current="step"]'))).toHaveCount(
      0,
    )
    await checkCurrentLocation(diagram, DiagramLocation.Others)
    await expectWorkspaceDevices(sender, linkedDevices)
    await sender.reload()
    await reconnectSyncVault(sender)
    await expectWorkspaceDevices(sender, linkedDevices)
    await openKeyringsPage(sender)
    await expect(sender.getByTestId('keyrings-hub')).toBeVisible()
    await expect(guide).toHaveCount(0)

    const replayContext = await newReceiver()
    await test.step('Reject a redeemed invitation', async () => {
      const replay = await replayContext.newPage()
      await shared.install(replay, drive)
      await replay.goto(localizeAppLinkForE2e(sender, invitation))
      await unlockInviteForCloud(replay, passphrase)
      const unavailable = replay.getByRole('heading', {
        name: 'Join link unavailable',
      })
      await connectInvitedCloud(replay, unavailable)
      await expect(
        replay.getByTestId('receiver-steps').locator('[aria-current="step"]'),
      ).toContainText('Connect this device')
      await expect(replay.getByTestId('receiver-save-offline')).toHaveCount(0)
      expect((await listLocalVaultEntries(replay)).length).toBe(0)
      await expect(sender.getByTestId('keyrings-hub')).toBeVisible()
      await expect(guide).toHaveCount(0)
    })
  })
})

enum SenderMode {
  High = 'high',
  Standard = 'standard',
}

async function joinWithSyncedPasskey(
  sender: Page,
  receiver: Page,
  choice: Locator,
  senderMode: SenderMode,
): Promise<void> {
  const drive = {
    fileName: 'same-passkey.yaml',
    accessToken: 'ya29.e2e_same_passkey',
  }
  const shared = createLocalE2eGoogleDriveVaultStub('', drive.fileName)
  await shared.install(sender, drive)
  await sender.goto('/app/')
  await waitForVaultInitialized(sender)
  if (senderMode === SenderMode.Standard) {
    // Only a pre-existing Standard member can be restored from its passkey.
    await seedStandardDevice(sender)
    await createStandardVaultFromKeyring(sender, 'Travel vault')
    await disableVaultIdleLock(sender)
    await openCloudSetupFromKeyring(sender)
    await sender.getByTestId('provider-option-oauth-file').click()
    await sender.getByTestId('guided-inventory-backup').click()
  } else {
    await createFirstRunKey(sender)
    await disableVaultIdleLock(sender)
    await sender.getByTestId('setup-start-cloud').click()
    await sender.getByTestId('provider-option-oauth-file').click()
    await createFirstCloudVault(sender, 'Travel vault')
  }
  await expect(sender.getByTestId('drive-invite-options')).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  await pickOnboardInviteAccount(sender)
  await sender.getByTestId('onboard-device-submit').click()
  const invitation = await (await showIssuedEnrollmentLink(sender)).inputValue()
  const passphrase = await sender
    .getByTestId('onboard-passphrase-display')
    .innerText()

  await shared.install(receiver, drive)
  // Both isolated contexts already have the same original mock credential.
  // Only a fresh registration generates a new handle to sync.
  if (senderMode === SenderMode.High) await syncMockPasskey(sender, receiver)
  await receiver.goto(localizeAppLinkForE2e(sender, invitation))
  await receiver.getByTestId('receiver-protect-device').click()
  await choice.click()
  await expect(receiver.getByTestId('enrollment-password-input')).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  await unlockInviteForCloud(receiver, passphrase)
  await connectInvitedCloud(
    receiver,
    receiver.getByTestId('receiver-save-offline'),
  )
  await openVaultAfterKeyringJoin(receiver)
}

async function expectDevicesAcrossReload(
  page: Page,
  expected: typeof linkedDevices,
): Promise<void> {
  await expectWorkspaceDevices(page, expected)
  await disableLoginAutoUnlock(page)
  await page.reload()
  await expect(page.getByTestId('login-gate')).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  await reconnectSyncVault(page)
  await expectWorkspaceDevices(page, expected)
}

test('a synced passkey can protect a new device without restoring the first device', async ({
  page: sender,
  newReceiver,
}) => {
  const receiver = await (await newReceiver()).newPage()
  await joinWithSyncedPasskey(
    sender,
    receiver,
    receiver.getByTestId('receiver-add-new-device'),
    SenderMode.High,
  )
  await expectDevicesAcrossReload(receiver, linkedDevices)
  await sender.bringToFront()
  await expect(sender.getByTestId('setup-device-count')).toHaveText(
    '2 devices linked',
    { timeout: NOTIFICATION_TIMEOUT_MS },
  )
  await expectDevicesAcrossReload(sender, linkedDevices)
})

test('restoring the same device with a synced passkey preserves one membership', async ({
  page: sender,
  newReceiver,
}) => {
  const receiver = await (await newReceiver()).newPage()
  await joinWithSyncedPasskey(
    sender,
    receiver,
    receiver.getByTestId('device-protection-use-existing-choice'),
    SenderMode.Standard,
  )
  await expectDevicesAcrossReload(receiver, restoredDevice)
  await sender.bringToFront()
  await expectDevicesAcrossReload(sender, restoredDevice)
})

test('an invalid invite stays on step 04 in either language on a narrow screen', async ({
  page,
}) => {
  await page.setViewportSize({ width: 320, height: 700 })
  await page.goto('/app/#enroll=invalid-invitation')
  await waitForVaultInitialized(page)
  const receiving = page.getByTestId('receiver-setup-guide')
  const diagram = receiving.getByTestId('setup-diagram')
  await checkDiagramTitle(diagram)
  const steps = receiving.getByTestId('receiver-steps')
  await expect(steps.locator('[aria-current="step"]')).toContainText(
    'Connect this device',
  )
  await expect(
    receiving.getByRole('heading', { name: 'Join link unavailable' }),
  ).toBeVisible()
  await expect(page.getByTestId('receiver-connect-cloud')).toHaveCount(0)
  await expect(page.getByTestId('receiver-save-offline')).toHaveCount(0)
  await page.getByTestId('header-mobile-tools-btn').click()
  await page
    .getByTestId('header-mobile-tools')
    .getByTestId('header-language-select')
    .click()
  await page.getByTestId('header-language-option-ru').click()
  await checkDiagramTitle(diagram, ruLocale)
  await expect(steps.locator('[aria-current="step"]')).toContainText(
    'Подключить устройство',
  )
  await expect(
    receiving.getByRole('heading', {
      name: 'Ссылка для подключения недоступна',
    }),
  ).toBeVisible()
  expect(
    await receiving.evaluate((node) => node.scrollWidth <= node.clientWidth),
  ).toBe(true)
})

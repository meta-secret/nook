import { test, expect, type BrowserContext, type Page } from './fixtures'
import {
  createIsolatedContext,
  ENROLLMENT_UNLOCK_TIMEOUT_MS,
  NookAppLogAttachmentName,
  attachNookLogsForTest,
  flushNookLogPersistQueue,
  localizeAppLinkForE2e,
  readPersistedAppLogs,
  UI_TIMEOUT_MS,
  parseJson,
  PROVIDER_CREDENTIAL_KEYS,
  readStringProperty,
  requireRecord,
  waitForVaultAppMount,
  SENTINEL_APP,
} from './helpers'

test(
  'keeps keyboard focus in the chosen dashboard and permits a pending passkey prompt after Back',
  SENTINEL_APP,
  async ({ page }) => {
    await page.addInitScript(() => {
      localStorage.setItem('nook_e2e_manual_passkey', 'true')
    })
    await page.goto('/')
    await waitForVaultAppMount(page)
    await page.getByTestId('get-started-path-sentinel').click()
    const terminal = page.getByTestId('sentinel-dashboard-terminal')
    const back = page.getByTestId('sentinel-dashboard-back')
    const app = page.locator('#app')
    await terminal.press('Enter')
    const workspace = page.getByTestId('sentinel-terminal-dashboard')
    await expect(workspace).toBeFocused()
    const dialog = page.getByRole('dialog')
    await expect(dialog).toHaveAccessibleName(/\S/)
    await expect(dialog).toHaveAttribute('aria-modal', 'true')
    await page.keyboard.press('Escape')
    await expect(workspace).toBeFocused()
    await expect(app).toHaveJSProperty('inert', true)
    const last = workspace.locator('[data-participant-count]').last()
    await last.press('Tab')
    const first = dialog.locator('summary, button').first()
    await expect(first).toBeFocused()
    await page.keyboard.press('Shift+Tab')
    await expect(last).toBeFocused()
    const name = workspace.getByTestId('sentinel-genesis-name-input')
    await expect(name).toHaveValue('')
    await expect(name).toHaveAccessibleName(/\S/)
    await workspace
      .getByTestId('sentinel-genesis-participant-count')
      .press('Enter')
    await workspace.getByTestId('sentinel-genesis-threshold').press('Enter')
    const start = workspace.getByTestId('sentinel-genesis-start')
    await expect(start).toBeDisabled()
    await name.fill('Terminal quorum')
    await expect(start).toBeEnabled()
    await name.press('Tab')
    await expect(start).toBeFocused()
    await back.press('Enter')
    await expect(app).toHaveJSProperty('inert', false)
    await expect(terminal).toBeFocused()

    const cards = page.getByTestId('sentinel-dashboard-card-stack')
    await cards.press('Enter')
    await expect(
      page.getByTestId('sentinel-card-stack-dashboard'),
    ).toBeFocused()
    await page.getByTestId('sentinel-onboarding-create-keys').click()
    const dismiss = page.getByTestId('passkey-auth-overlay-dismiss')
    await expect(dismiss).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
    await dismiss.focus()
    await expect(dismiss).toBeFocused()
    await back.press('Enter')
    await expect(cards).toBeFocused()
    await dismiss.focus()
    await expect(dismiss).toBeFocused()
    await dismiss.press('Enter')
    await expect(page.getByTestId('passkey-auth-overlay')).toHaveCount(0)
    await expect(cards).toBeEnabled()
  },
)

test.describe(
  'Sentinel member onboarding and unlock ceremony',
  SENTINEL_APP,
  () => {
    test.describe.configure({ mode: 'serial' })
    test.setTimeout(180_000)

    let deviceA: Page
    let deviceB: Page
    let deviceC: Page
    let contextA: BrowserContext
    let contextB: BrowserContext
    let contextC: BrowserContext
    let memberStoreId = ''

    test.beforeAll(async ({ browser }) => {
      contextA = await createIsolatedContext(browser)
      contextB = await createIsolatedContext(browser)
      contextC = await createIsolatedContext(browser)
      deviceA = await contextA.newPage()
      deviceB = await contextB.newPage()
      deviceC = await contextC.newPage()
    })

    test.afterAll(async () => {
      await deviceA?.close()
      await deviceB?.close()
      await deviceC?.close()
      await contextA?.close()
      await contextB?.close()
      await contextC?.close()
    })

    test('completes local 2-of-3 Sentinel onboarding and unlock through the browser UI', async () => {
      await deviceA.goto('/')
      await waitForVaultAppMount(deviceA)
      await expect(deviceA.getByTestId('get-started-path-chooser')).toBeVisible(
        {
          timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
        },
      )
      await deviceA.getByTestId('get-started-path-sentinel').click()
      await deviceA.getByTestId('sentinel-dashboard-card-stack').click()
      await deviceA.getByTestId('sentinel-onboarding-create-keys').click()
      const passkeyOverlay = deviceA.getByTestId('passkey-auth-overlay')
      const nameStep = deviceA.getByTestId('sentinel-genesis-name-step')
      const policyStep = deviceA.getByTestId('sentinel-genesis-policy-step')
      await expect
        .poll(
          async () =>
            (await passkeyOverlay.isVisible()) || (await nameStep.isVisible()),
          { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS },
        )
        .toBe(true)
      if (await passkeyOverlay.isVisible()) {
        await deviceA
          .getByTestId('device-protection-create-new-choice')
          .click({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
        const setupBtn = deviceA.getByTestId('device-protection-setup-btn')
        await expect(setupBtn).toBeEnabled({
          timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
        })
        await setupBtn.click({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
      }
      await expect(nameStep).toBeVisible({
        timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
      })
      const name = deviceA.getByTestId('sentinel-genesis-name-input')
      const continueToPolicy = deviceA.getByTestId(
        'sentinel-onboarding-continue-policy',
      )
      await name.fill('   ')
      await expect(continueToPolicy).toBeDisabled()
      await name.fill('Sentinel quorum')
      await expect(continueToPolicy).toBeEnabled()
      await continueToPolicy.press('Enter')
      await expect(policyStep).toBeVisible()
      await deviceA.getByTestId('sentinel-genesis-participant-count').click()
      await deviceA.getByTestId('sentinel-participant-count-option-3').click()
      await deviceA.getByTestId('sentinel-onboarding-continue-devices').click()
      await expect(
        deviceA.getByTestId('sentinel-genesis-participant-fields'),
      ).toBeVisible()

      const genesisRequest = deviceA.getByTestId(
        'sentinel-genesis-request-output',
      )
      await expect(genesisRequest).toBeVisible({ timeout: UI_TIMEOUT_MS })
      await expect(genesisRequest).toHaveJSProperty('readOnly', true)
      const invitationLink = await genesisRequest.inputValue()
      expect(invitationLink).toContain('#sentinel-request=')
      expect(invitationLink.length).toBeGreaterThan(20)

      async function connectParticipant(participantDevice: Page) {
        await participantDevice.addInitScript(() => {
          if (location.protocol === 'http:' || location.protocol === 'https:')
            localStorage.setItem('nook_e2e_manual_passkey', 'true')
        })
        await participantDevice.goto(
          localizeAppLinkForE2e(deviceA, invitationLink),
        )
        await waitForVaultAppMount(participantDevice)
        await expect(
          participantDevice.getByTestId('sentinel-genesis-participant-step'),
        ).toBeVisible({ timeout: UI_TIMEOUT_MS })
        await expect(
          participantDevice.getByTestId('sentinel-genesis-connect-device'),
        ).toBeVisible()
        await participantDevice
          .getByTestId('sentinel-genesis-connect-device')
          .click()
        const participantPasskeyOverlay = participantDevice.getByTestId(
          'passkey-auth-overlay',
        )
        await expect(participantPasskeyOverlay).toBeVisible({
          timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
        })
        await participantDevice
          .getByTestId('device-protection-create-new-choice')
          .click({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
        const participantSetupButton = participantDevice.getByTestId(
          'device-protection-setup-btn',
        )
        await expect(participantSetupButton).toBeEnabled({
          timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
        })
        await participantSetupButton.click({
          timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
        })
        const participantResponseOutput = participantDevice.getByTestId(
          'sentinel-genesis-generated-response',
        )
        await expect(participantResponseOutput).toBeVisible({
          timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
        })
        const responseLink = await participantResponseOutput.inputValue()
        expect(responseLink).toContain('#sentinel-response=')
        return responseLink
      }

      async function addParticipant(
        responseLink: string,
        participantName: string,
      ) {
        await deviceA.goto(localizeAppLinkForE2e(deviceA, responseLink))
        await expect(
          deviceA.getByTestId('sentinel-genesis-authentication-ready'),
        ).toBeVisible({ timeout: UI_TIMEOUT_MS })
        await deviceA
          .getByTestId('sentinel-genesis-participant-name')
          .fill(participantName)
        await deviceA.getByTestId('sentinel-genesis-add-participant').click()
        await expect(
          deviceA.getByRole('button').filter({ hasText: participantName }),
        ).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
      }

      const [responseB, responseC] = await Promise.all([
        connectParticipant(deviceB),
        connectParticipant(deviceC),
      ])
      await addParticipant(responseB, 'Member device B')
      await addParticipant(responseC, 'Member device C')
      await expect(
        deviceA.getByTestId('sentinel-genesis-participant-count'),
      ).toHaveCount(0)
      await expect(
        deviceA.getByTestId('sentinel-genesis-finalize'),
      ).toBeEnabled()
      await deviceA.getByTestId('sentinel-genesis-finalize').click()

      await expect(
        deviceA.getByTestId('sentinel-choose-sync-provider'),
      ).toHaveCount(0)
      await expect(
        deviceA.getByTestId('sentinel-onboarding-delivery-actions'),
      ).toContainText('Empty Sentinel vault created')
      await expect(
        deviceA.getByText('Choose where the vault syncs'),
      ).toHaveCount(0)

      const participantDeliveries = deviceA.getByTestId(
        'sentinel-genesis-delivery',
      )
      await expect(participantDeliveries).toHaveCount(2, {
        timeout: UI_TIMEOUT_MS,
      })
      const deviceBDelivery = await participantDeliveries
        .nth(0)
        .getByTestId('sentinel-genesis-delivery-output')
        .inputValue()
      const deviceCDelivery = await participantDeliveries
        .nth(1)
        .getByTestId('sentinel-genesis-delivery-output')
        .inputValue()
      const parsedDelivery = requireRecord(
        parseJson(deviceBDelivery),
        'Sentinel delivery payload',
      )
      memberStoreId = readStringProperty(
        parsedDelivery,
        'storeId',
        'Sentinel delivery payload',
      )
      expect(memberStoreId.length).toBeGreaterThan(0)
      for (const delivery of [deviceBDelivery, deviceCDelivery]) {
        // The credential keys of every provider variant: GitHub `token`, Drive
        // `accessToken`, iCloud `webAuthToken` and S3 `secretAccessKey`.
        for (const credentialKey of PROVIDER_CREDENTIAL_KEYS) {
          expect(delivery).not.toContain(`"${credentialKey}"`)
        }
      }

      async function receiveParticipantShare(
        participantDevice: Page,
        delivery: string,
      ) {
        const deliveryInput = participantDevice.getByTestId(
          'sentinel-genesis-receive-share-input',
        )
        await expect(deliveryInput).toBeVisible()
        await deliveryInput.fill(delivery)
        const receiveButton = participantDevice.getByTestId(
          'sentinel-genesis-receive-share',
        )
        await expect(receiveButton).toBeEnabled()
        await receiveButton.click()
        await expect(deliveryInput).toHaveValue('')
        await expect(
          participantDevice.getByTestId('sentinel-unlock-participant-helper'),
        ).toBeVisible({ timeout: UI_TIMEOUT_MS })
      }

      await receiveParticipantShare(deviceB, deviceBDelivery)
      await receiveParticipantShare(deviceC, deviceCDelivery)

      const ownerProviderCount = await deviceA.evaluate(() => {
        return (
          window as Window & { __nookVault?: { syncProviders: unknown[] } }
        ).__nookVault?.syncProviders.length
      })
      expect(ownerProviderCount).toBe(0)

      const continueToUnlock = deviceA.getByTestId(
        'sentinel-genesis-delivery-complete',
      )
      await expect(continueToUnlock).toBeDisabled()
      const acknowledgement = deviceA.getByTestId(
        'sentinel-genesis-delivery-acknowledgement',
      )
      await expect(acknowledgement).not.toBeChecked()
      await acknowledgement.press('Space')
      await expect(acknowledgement).toBeChecked()
      await expect(continueToUnlock).toBeEnabled()
      await continueToUnlock.click()
      await expect(deviceA.getByTestId('sentinel-ceremony-panel')).toBeVisible({
        timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
      })
      await deviceA.getByTestId('sentinel-unlock-start-btn').click()
      const unlockRequestOutput = deviceA.getByTestId(
        'sentinel-unlock-request-output',
      )
      try {
        await expect(unlockRequestOutput).toBeVisible({
          timeout: UI_TIMEOUT_MS,
        })
      } catch (error) {
        await attachNookLogsForTest(deviceA, test.info(), {
          attachmentName: NookAppLogAttachmentName.SentinelInitiator,
          print: true,
        })
        throw error
      }
      const unlockRequest = await unlockRequestOutput.inputValue()
      expect(unlockRequest).not.toContain('mnemonic')
      expect(unlockRequest).not.toContain('share_mnemonic')
      await expect(
        deviceA.getByTestId('sentinel-unlock-progress'),
      ).toContainText('1/2')
      await expect(
        deviceA.getByTestId('sentinel-unlock-finalize-btn'),
      ).toBeDisabled()

      const deliverySelect = deviceB.getByTestId(
        'sentinel-unlock-delivery-select',
      )
      await deviceB
        .getByTestId('sentinel-unlock-participant-request-input')
        .fill(unlockRequest)
      const createUnlockResponse = deviceB.getByTestId(
        'sentinel-unlock-create-response-btn',
      )
      await expect(createUnlockResponse).toBeDisabled()
      await deliverySelect.click()
      await deviceB
        .getByTestId(`sentinel-unlock-delivery-${memberStoreId}`)
        .click()
      await expect(deliverySelect).toContainText(memberStoreId)
      await expect(createUnlockResponse).toBeEnabled()
      await createUnlockResponse.click()
      const opaqueResponseOutput = deviceB.getByTestId(
        'sentinel-unlock-generated-response-output',
      )
      await expect(opaqueResponseOutput).toBeVisible({ timeout: UI_TIMEOUT_MS })
      const opaqueResponse = await opaqueResponseOutput.inputValue()
      expect(opaqueResponse.length).toBeGreaterThan(20)
      expect(opaqueResponse).not.toContain('mnemonic')
      expect(opaqueResponse).not.toContain('share_mnemonic')

      await deviceA
        .getByTestId('sentinel-unlock-response-input')
        .fill(opaqueResponse)
      await deviceA.getByTestId('sentinel-unlock-add-response-btn').click()
      await expect(
        deviceA.getByTestId('sentinel-unlock-progress'),
      ).toContainText('2/2')
      await expect(
        deviceA.getByTestId('sentinel-unlock-finalize-btn'),
      ).toBeEnabled()
      await deviceA.getByTestId('sentinel-unlock-finalize-btn').click()
      await expect(deviceA.getByTestId('vault-panel')).toBeVisible({
        timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
      })
      await expect(deviceA.getByTestId('secret-row')).toHaveCount(0)
      const providerCountAfterUnlock = await deviceA.evaluate(() => {
        return (
          window as Window & { __nookVault?: { syncProviders: unknown[] } }
        ).__nookVault?.syncProviders.length
      })
      expect(providerCountAfterUnlock).toBe(0)

      await flushNookLogPersistQueue(deviceA)
      const logs = JSON.stringify(await readPersistedAppLogs(deviceA, 1000))
      expect(logs).not.toContain(opaqueResponse)
    })
  },
)

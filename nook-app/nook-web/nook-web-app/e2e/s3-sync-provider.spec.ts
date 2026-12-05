import { expect, test, type Page } from './fixtures'
import {
  addSecret,
  addS3FromProtection,
  answerPasskeyPromptBeforeJoin,
  connectInvitedCloud,
  unlockInviteForCloud,
  clearBrowserVault,
  submitFirstRunS3Connection,
  inspectS3InGuidedSetup,
  switchToVaultFromIdentities,
  connectS3OnRecoveryScreen,
  openLoginProviderSetup,
  createFirstRunKey,
  createIsolatedContext,
  E2E_IDENTITY_PASSPHRASE,
  ENROLLMENT_UNLOCK_TIMEOUT_MS,
  expectIdentityMembers,
  joinIdentityThroughCode,
  keepSecretOnS3,
  keepIdentityWithoutVault,
  unlockVaultlessIdentity,
  localizeAppLinkForE2e,
  ManagePage,
  openIdentityPanel,
  openManagePage,
  openOnboardDevicePanel,
  openStoreId,
  openVaultAfterIdentityJoin,
  openVaultPage,
  redeemIdentityEnrollmentCode,
  revealSecretValue,
  submitOnboardEnrollmentCode,
  uniqueS3KeyPrefix,
  uniqueSecretKey,
  UI_TIMEOUT_MS,
  waitForSecretOnDevice,
  disableLoginAutoUnlock,
  saveApiKeyInVault,
  waitForVaultSyncIdle,
  unlockVaultOnLogin,
} from './helpers'
import type { S3KeptKeyring } from './helpers'
import {
  LOCAL_S3_ENDPOINT,
  LocalS3Identity,
  localS3Credentials,
} from '../../nook-web-extension/scripts/local-s3'
import enLocale from '../../../nook-platform/nook-app-common/locales/en.json' with { type: 'json' }

const KEYRING_NAME = 'S3 keyring'
const SECRET_VALUE = 's3-sync-provider-secret-value'

/** Count object classes only. Signed URLs, headers and payloads stay out of diagnostics. */
function observeSync(page: Page) {
  const traffic = {
    eventLists: 0,
    segmentLists: 0,
    manifestLists: 0,
    eventReads: 0,
    segmentReads: 0,
    namespaceLists: 0,
    eventWrites: 0,
    vaultAttempts: 0,
    unconditionalWrites: 0,
    vaultPublishers: new Set<string>(),
    identityPublishers: new Set<string>(),
  }
  page.on('request', (request) => {
    const url = new URL(request.url())
    if (url.origin !== new URL(LOCAL_S3_ENDPOINT).origin) return
    if (request.method() === 'GET') {
      const prefix = url.searchParams.getAll('prefix').join('')
      if (url.searchParams.has('list-type')) {
        if (prefix.endsWith('/events/')) traffic.eventLists++
        if (prefix.endsWith('/segments/')) traffic.segmentLists++
        if (prefix.endsWith('/manifests/')) traffic.manifestLists++
        else traffic.namespaceLists++
      } else if (url.pathname.includes('/events/')) traffic.eventReads++
      else if (url.pathname.includes('/segments/')) traffic.segmentReads++
    }
    if (request.method() === 'PUT' && url.pathname.includes('/manifests/')) {
      if (vaultManifest(url)) traffic.vaultAttempts++
      const headers = request.headers()
      if (!headers['if-match'] && headers['if-none-match'] !== '*')
        traffic.unconditionalWrites++
    }
  })
  page.on('response', (response) => {
    if (!response.ok() || response.request().method() !== 'PUT') return
    const url = new URL(response.url())
    if (url.origin !== new URL(LOCAL_S3_ENDPOINT).origin) return
    const path = url.pathname
    if (/\/store_[^/]+\/events\//.test(path)) traffic.eventWrites++
    if (!path.includes('/manifests/')) return
    const publishers = path.includes('/log/manifests/')
      ? traffic.identityPublishers
      : traffic.vaultPublishers
    publishers.add(path)
  })
  return traffic
}

function expectManifestSync(traffic: ReturnType<typeof observeSync>) {
  expect(traffic.manifestLists).toBeGreaterThan(0)
  expect(traffic.eventLists).toBe(0)
  expect(traffic.segmentLists).toBe(0)
  expect(traffic.unconditionalWrites).toBe(0)
}

async function completedSync(page: Page) {
  await waitForVaultSyncIdle(page)
  // A queued provider refresh can still own the operation. Retry only a skipped
  // request. A provider error must fail the test, never be masked by a retry.
  await expect
    .poll(
      () =>
        page.evaluate(async () => {
          const vault = window.__nookVault
          if (!vault) throw new Error('Missing vault session')
          const result = await vault.manualSync()
          if (result.isErr()) throw new Error(result.error.translationKey)
          return result.value
        }),
      { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS },
    )
    .toBe('synced')
}

function vaultManifest(url: URL) {
  return (
    url.origin === new URL(LOCAL_S3_ENDPOINT).origin &&
    /\/store_[^/]+\/manifests\/[a-f0-9]+\.json$/.test(url.pathname)
  )
}

/** The keyring this spec keeps on S3 under `keyPrefix`, with its secret. */
function keptKeyring(keyPrefix: string): S3KeptKeyring {
  return { keyPrefix, keyringName: KEYRING_NAME, secretValue: SECRET_VALUE }
}

/** Issue an invite whose S3 provider gives the new device `keyChoice`, the
 * value of one of the invite's key chips. */
async function issueS3Invite(page: Page, keyChoice: string): Promise<string> {
  await openOnboardDevicePanel(page)
  const clear = page.getByTestId('onboard-clear-code-btn')
  if (await clear.isVisible()) await clear.click()
  const settings = page.getByTestId('invite-provider-settings')
  await settings.click()
  const chip = page.getByTestId(`onboard-key-option-${keyChoice}`)
  await chip.click({ timeout: UI_TIMEOUT_MS })
  await expect(chip).toBeChecked()
  await settings.click()
  const field = await submitOnboardEnrollmentCode(page, E2E_IDENTITY_PASSPHRASE)
  const link = await field.inputValue()
  expect(link).toContain('#enroll=')
  return localizeAppLinkForE2e(page, link.trim())
}

/** A fresh app opens the invite link on its own clean store. */
async function openInviteOnFreshApp(joiner: Page, link: string): Promise<void> {
  await joiner.goto('/app/')
  await clearBrowserVault(joiner)
  await joiner.goto(link)
  await expect(joiner.getByTestId('join-this-device')).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
}

// Every test keeps its objects under its own key prefix in the shared local
// bucket, so the tests run in parallel and never see each other's keyrings.
test.describe('S3-compatible storage as the sync provider', () => {
  test('unchanged sync reads manifests without listing history or downloading known events', async ({
    page,
  }) => {
    const traffic = observeSync(page)
    await keepSecretOnS3(page, keptKeyring(uniqueS3KeyPrefix('steady')))
    await completedSync(page)
    const before = { ...traffic }
    await completedSync(page)
    await expect
      .poll(() => traffic.manifestLists)
      .toBeGreaterThan(before.manifestLists)
    await waitForVaultSyncIdle(page)
    expect(traffic.segmentReads).toBe(before.segmentReads)
    expect(traffic.namespaceLists).toBe(before.namespaceLists)
    expect(traffic.eventReads).toBe(before.eventReads)
    expect(traffic.eventWrites).toBe(before.eventWrites)
    expectManifestSync(traffic)
  })

  test('a restart publishes an interrupted save and a peer reads it without scanning events', async ({
    page,
    browser,
  }) => {
    test.setTimeout(180_000)
    const traffic = observeSync(page)
    const initial = await keepSecretOnS3(
      page,
      keptKeyring(uniqueS3KeyPrefix('retry')),
    )
    const context = await createIsolatedContext(browser)
    try {
      const peer = await context.newPage()
      const peerTraffic = observeSync(peer)
      await joinIdentityThroughCode({
        member: page,
        joiner: peer,
        expectedMembers: 2,
      })
      await waitForSecretOnDevice(peer, initial.key)
      await openVaultPage(page)
      await completedSync(page)
      const before = traffic.eventWrites
      const key = uniqueSecretKey('interrupted')
      const manifest = vaultManifest
      let failed = 0
      await page.route(manifest, async (route) => {
        if (route.request().method() !== 'PUT') return route.fallback()
        failed++
        await route.abort('failed')
      })
      await saveApiKeyInVault(page, key, SECRET_VALUE)
      await expect
        .poll(() => failed, { timeout: UI_TIMEOUT_MS })
        .toBeGreaterThan(0)
      expect(traffic.eventWrites).toBeGreaterThan(before)
      await waitForVaultSyncIdle(page)
      await expect(page.getByTestId('add-secret-panel')).toBeHidden()
      await expect(
        page.getByTestId('secret-row').filter({ hasText: key }),
      ).toHaveCount(1)
      await completedSync(peer)
      const row = peer.getByTestId('secret-row').filter({ hasText: key })
      await expect(row).toHaveCount(0)
      await disableLoginAutoUnlock(page)
      const priorAttempts = traffic.vaultAttempts
      await page.reload()
      await page.unroute(manifest)
      await unlockVaultOnLogin(page)
      await completedSync(page)
      expect(traffic.vaultAttempts).toBeGreaterThan(priorAttempts)
      await completedSync(peer)
      await waitForSecretOnDevice(peer, key)
      await expect(row).toHaveCount(1)
      expect(await revealSecretValue(peer, key)).toBe(SECRET_VALUE)
      expectManifestSync(traffic)
      expectManifestSync(peerTraffic)
    } finally {
      await context.close()
    }
  })

  test('a committed pointer survives a lost response without a second publication', async ({
    page,
  }) => {
    const traffic = observeSync(page)
    await keepSecretOnS3(page, keptKeyring(uniqueS3KeyPrefix('lost-ack')))
    await waitForVaultSyncIdle(page)
    const attempts = traffic.vaultAttempts
    let committed = 0
    await page.route(vaultManifest, async (route) => {
      if (route.request().method() !== 'PUT') return route.fallback()
      const response = await route.fetch()
      if (!response.ok()) return route.fulfill({ response })
      committed++
      await route.abort('failed')
    })
    const key = uniqueSecretKey('lost-ack')
    await saveApiKeyInVault(page, key, SECRET_VALUE)
    await expect.poll(() => committed).toBe(1)
    await waitForVaultSyncIdle(page)
    await expect(page.getByTestId('add-secret-panel')).toBeHidden()
    await expect(
      page.getByTestId('secret-row').filter({ hasText: key }),
    ).toHaveCount(1)
    await page.unroute(vaultManifest)
    await completedSync(page)
    await disableLoginAutoUnlock(page)
    await page.reload()
    await unlockVaultOnLogin(page)
    await completedSync(page)
    expect(traffic.vaultAttempts).toBe(attempts + 1)
    expect(committed).toBe(1)
    expect(await revealSecretValue(page, key)).toBe(SECRET_VALUE)
    expectManifestSync(traffic)
  })

  test('first run creates a keyring on S3, and its vault opens and keeps a secret', async ({
    page,
  }) => {
    const secret = await keepSecretOnS3(
      page,
      keptKeyring(uniqueS3KeyPrefix('create')),
    )

    expect(await revealSecretValue(page, secret.key)).toBe(secret.value)
  })

  test('an invite carries the S3 connection to another app, which reads the secret through S3', async ({
    page,
    browser,
  }) => {
    test.setTimeout(180_000)
    const owner = observeSync(page)
    const ownerMarkers = owner.vaultPublishers
    const secret = await keepSecretOnS3(
      page,
      keptKeyring(uniqueS3KeyPrefix('invite')),
    )
    const joinerContext = await createIsolatedContext(browser)
    try {
      const joiner = await joinerContext.newPage()
      const peer = observeSync(joiner)
      const joinerMarkers = peer.vaultPublishers

      await joinIdentityThroughCode({
        member: page,
        joiner,
        expectedMembers: 2,
      })

      await waitForSecretOnDevice(joiner, secret.key)
      expect(await revealSecretValue(joiner, secret.key)).toBe(secret.value)

      const key = uniqueSecretKey('s3-joiner')
      await addSecret(joiner, key, 'joiner-value')
      await openVaultPage(page)
      await waitForSecretOnDevice(page, key)
      expect(await revealSecretValue(page, key)).toBe('joiner-value')
      await expect.poll(() => joinerMarkers.size).toBe(1)
      expect(ownerMarkers.size).toBe(1)
      const paths = new Set([...ownerMarkers, ...joinerMarkers])
      expect(paths.size).toBe(2)
      const folders = new Set(
        [...paths].map((path) => path.slice(0, path.lastIndexOf('/'))),
      )
      expect(folders.size).toBe(1)
      expectManifestSync(owner)
      expectManifestSync(peer)
      expect(owner.identityPublishers.size).toBe(1)
      expect(peer.identityPublishers.size).toBe(1)
    } finally {
      await joinerContext.close()
    }
  })

  test('an invite can leave the S3 key to the new device or carry a saved spare key', async ({
    page,
    browser,
  }) => {
    test.setTimeout(300_000)
    const secret = await keepSecretOnS3(
      page,
      keptKeyring(uniqueS3KeyPrefix('keys')),
    )
    const deviceB = localS3Credentials(LocalS3Identity.DeviceB)

    // Add key on the invite page opens the Sync page with that provider's
    // Add key form; the spare is saved beside the key in use.
    await openOnboardDevicePanel(page)
    await page.getByTestId('invite-provider-settings').click()
    await page.locator('[data-testid^="onboard-add-key-"]').click()
    const form = page.getByTestId('s3-add-key-form')
    await expect(form).toBeVisible({ timeout: UI_TIMEOUT_MS })
    await form
      .getByTestId('s3-add-key-access-key-id-input')
      .fill(deviceB.accessKeyId)
    await form
      .getByTestId('s3-add-key-secret-access-key-input')
      .fill(deviceB.secretAccessKey)
    await form.getByTestId('s3-add-key-save').click()
    await expect(form).toHaveCount(0, { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
    await expect(
      page.getByTestId(`s3-remove-key-${deviceB.accessKeyId}`),
    ).toBeVisible()

    // An invite with no key: the new device enters its own before joining.
    const keylessLink = await issueS3Invite(page, 'joiner')
    const keylessContext = await createIsolatedContext(browser)
    try {
      const joiner = await keylessContext.newPage()
      await openInviteOnFreshApp(joiner, keylessLink)
      await unlockInviteForCloud(joiner, E2E_IDENTITY_PASSPHRASE)
      const keys = joiner.getByTestId('join-provider-keys')
      await connectInvitedCloud(joiner, keys)
      // The location is named; no key from the invite is on screen.
      await expect(keys.getByTestId('join-provider-key-label')).toContainText(
        'nook-dev',
      )
      await expect(keys).not.toContainText(deviceB.secretAccessKey)
      await keys
        .getByTestId('join-s3-access-key-id-input')
        .fill(deviceB.accessKeyId)
      await keys
        .getByTestId('join-s3-secret-access-key-input')
        .fill(deviceB.secretAccessKey)
      await joiner.getByTestId('submit-enrollment-code-btn').click()
      await openVaultAfterIdentityJoin(joiner)
      await waitForSecretOnDevice(joiner, secret.key)
      expect(await revealSecretValue(joiner, secret.key)).toBe(secret.value)
    } finally {
      await keylessContext.close()
    }
    await expectIdentityMembers(page, 2)

    // An invite carrying the saved spare key joins with no key typed, and
    // the new device signs with that key.
    const spareLink = await issueS3Invite(page, `saved:${deviceB.accessKeyId}`)
    const spareContext = await createIsolatedContext(browser)
    try {
      const joiner = await spareContext.newPage()
      await openInviteOnFreshApp(joiner, spareLink)
      await redeemIdentityEnrollmentCode(joiner, E2E_IDENTITY_PASSPHRASE)
      await expect(joiner.getByTestId('join-provider-keys')).toHaveCount(0)
      await openVaultAfterIdentityJoin(joiner)
      await waitForSecretOnDevice(joiner, secret.key)
      expect(await revealSecretValue(joiner, secret.key)).toBe(secret.value)
      await openManagePage(joiner, ManagePage.Sync)
      await expect(joiner.getByTestId('s3-key-row').first()).toContainText(
        deviceB.accessKeyId,
        { timeout: UI_TIMEOUT_MS },
      )
    } finally {
      await spareContext.close()
    }
  })

  test('another app on the same S3 location asks to join, is approved, and reads the secret', async ({
    page,
    browser,
  }) => {
    test.setTimeout(180_000)
    const keyPrefix = uniqueS3KeyPrefix('request')
    const secret = await keepSecretOnS3(page, keptKeyring(keyPrefix))
    const storeId = await openStoreId(page)
    const joinerContext = await createIsolatedContext(browser)
    try {
      const joiner = await joinerContext.newPage()
      await joiner.goto('/app/')
      await openLoginProviderSetup(joiner)

      // Its own key on the same location lists a keyring it is not a
      // member of; asking to join writes the request there.
      await connectS3OnRecoveryScreen(joiner, {
        keyPrefix,
        identity: LocalS3Identity.DeviceB,
      })
      const listed = joiner.getByTestId('provider-identity')
      await listed.locator('[data-decision="askToJoin"]').click()
      const pending = listed.and(
        joiner.locator('[data-standing="joinRequested"]'),
      )
      await answerPasskeyPromptBeforeJoin(joiner, pending)
      await expect(pending).toBeVisible({
        timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
      })

      const requestedId = await pending.getAttribute('data-identity-id')
      if (!requestedId)
        throw new Error('Pending request has no keyring identity')

      // The member reads and approves the request. Its success message
      // appears after the approval has reached every mount.
      await openManagePage(page, ManagePage.Devices)
      const syncNow = page.getByTestId('identity-sync-now-btn')
      await expect(syncNow).toBeEnabled({
        timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
      })
      await syncNow.click()
      const request = page.getByTestId('identity-join-request')
      await expect(request).toBeVisible({
        timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
      })
      const approve = request.getByTestId('identity-join-request-approve')
      await expect(approve).toBeEnabled({
        timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
      })
      await approve.click()
      await expect(
        page
          .getByTestId('app-success')
          .getByText(enLocale.identity_control.join_request_approved, {
            exact: true,
          }),
      ).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
      await expect(request).toHaveCount(0, {
        timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
      })

      // Resume the original applicant and read its approval from the same S3 location.
      await joiner.goto('/app/')
      const resume = joiner.getByTestId('resume-keyring-setup')
      await expect(resume).toBeEnabled({
        timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
      })
      await resume.click()
      await inspectS3InGuidedSetup(joiner, {
        keyPrefix,
        identity: LocalS3Identity.DeviceB,
      })
      const approved = joiner.getByTestId('setup-identity')
      await expect(approved).toHaveAttribute('data-identity-id', requestedId, {
        timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
      })
      await expect(approved).toHaveAttribute('data-setup', 'continue')
      await approved.getByTestId('inventory-keyring-toggle').click()
      await expect(approved.getByTestId('setup-identity-join')).toHaveCount(0)
      await approved.getByTestId('setup-identity-continue').click()
      await expect(joiner.getByTestId('invite-row-link')).toBeVisible({
        timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
      })
      await joiner.getByTestId('add-device-skip').click()
      await expect(joiner.getByTestId('identity-card')).toHaveAttribute(
        'data-identity-id',
        requestedId,
        { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS },
      )
      await switchToVaultFromIdentities(joiner, storeId)
      expect(await openStoreId(joiner)).toBe(storeId)
      await waitForSecretOnDevice(joiner, secret.key)
      expect(await revealSecretValue(joiner, secret.key)).toBe(secret.value)
      await expectIdentityMembers(joiner, 2)
    } finally {
      await joinerContext.close()
    }
  })

  test('a key with no access to the bucket explains the failure and can be edited', async ({
    page,
  }) => {
    await page.goto('/app/')
    await createFirstRunKey(page)

    await submitFirstRunS3Connection(page, {
      keyPrefix: uniqueS3KeyPrefix('refused'),
      identity: LocalS3Identity.NoAccess,
    })

    const alert = page.getByTestId('guided-inventory-error')
    await expect(alert).toHaveText(enLocale.errors.s3_key_access_denied, {
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(page.getByTestId('guided-inventory-backup')).toHaveCount(0)
    await expect(page.getByTestId('setup-prepare-invite')).toHaveCount(0)
    await page.getByTestId('guided-inventory-edit').click()
    await expect(page.getByTestId('guided-inventory-read')).toBeEnabled()
  })

  test('S3 added later from the protection checklist stays listed after a reload and unlock', async ({
    page,
  }) => {
    // A keyring kept on this browser only, with no vault, then S3 from its
    // card's "Set up this keyring" checklist.
    const card = await keepIdentityWithoutVault(page)
    await addS3FromProtection(page, {
      keyPrefix: uniqueS3KeyPrefix('protect'),
      identity: LocalS3Identity.DeviceA,
    })
    // Saving the provider updates the checklist before mount sync finishes.
    // The final return to the keyring card closes any open overview.
    await expect(
      page
        .getByTestId('app-success')
        .getByText(
          enLocale.provider_identities.set_up_here.replace(
            '{identity}',
            'Personal',
          ),
          { exact: true },
        ),
    ).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
    const protection = card.getByTestId('identity-protection-toggle')
    await expect(protection).toContainText('1 of 3 done', {
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await openIdentityPanel(page)
    const s3Row = page
      .getByTestId('identity-overview')
      .getByTestId('identity-panel-provider-s3')
    await expect(s3Row).toBeVisible()

    // A reload locks the keyring (e2e skips its automatic passkey unlock, as a
    // person's browser asks first); unlocking it from its card reads its
    // providers again, so S3 is still there.
    await page.evaluate(() => {
      localStorage.setItem('nook_e2e_manual_passkey', 'true')
    })
    await page.reload()
    await unlockVaultlessIdentity(page)
    await expect(protection).toContainText('1 of 3 done')
    await openIdentityPanel(page)
    await expect(s3Row).toBeVisible()
  })
})

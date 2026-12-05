import {
  completedSync,
  IncrementalSyncRequests,
  restartAndSync,
} from './incremental-sync-requests'
import { Effect, Latch } from 'effect'
import {
  test,
  expect,
  type Browser,
  type BrowserContext,
  type Page,
} from './fixtures'
import {
  addSecret,
  expectIdentityMembers,
  assertVaultReady,
  createIsolatedContext,
  disableLoginAutoUnlock,
  keepVaultIdleLockDisabled,
  unlockVaultOnLogin,
  disableVaultIdleLock,
  expandSettingsSection,
  expandSecretRow,
  triggerVaultSyncRefresh,
  openStorageSettings,
  issueIdentityEnrollmentCode,
  localizeAppLinkForE2e,
  openVaultAfterIdentityJoin,
  redeemIdentityEnrollmentCode,
  revealSecretValue,
  uniqueSecretKey,
  UI_TIMEOUT_MS,
  NOTIFICATION_TIMEOUT_MS,
  waitForGithubVaultState,
  waitForSecretOnDevice,
  waitForVaultOperationsIdle,
  waitForVaultSyncIdle,
  openVaultPage,
  openManagePage,
  ManagePage,
  type IssuedIdentityCode,
} from './helpers'
import { assertGenesisVaultYaml } from './vault-yaml'
import {
  createSyncTarget,
  installSyncRemoteOnPages,
  connectSyncGenesisDevice,
  e2eSyncProviderDef,
  resolveE2eSyncProvider,
  waitForSyncRemoteState,
  type SyncE2eTarget,
} from './sync-provider'

const providerLabel = e2eSyncProviderDef(resolveE2eSyncProvider()).label

// One worker per file — nested describes share the same remote timing and must not overlap.
test.describe.configure({ mode: 'serial' })

async function createMultiDevicePair(browser: Browser, targetName: string) {
  const target = createSyncTarget('', targetName)
  const contextA = await createIsolatedContext(browser)
  const contextB = await createIsolatedContext(browser)
  const deviceA = await contextA.newPage()
  const deviceB = await contextB.newPage()
  await disableVaultIdleLock(deviceB)
  await installSyncRemoteOnPages([deviceA, deviceB], target)
  await connectSyncGenesisDevice(deviceA, target)
  await disableVaultIdleLock(deviceA)
  return { contextA, contextB, deviceA, deviceB, target }
}

test.describe(`multi-device ${providerLabel} vault`, () => {
  test.setTimeout(120_000)

  let deviceA: Page
  let deviceB: Page
  let contextA: BrowserContext
  let contextB: BrowserContext
  let target: SyncE2eTarget

  const genesisSecretKey = uniqueSecretKey('e2e-md-genesis')
  const genesisSecretValue = 'genesis-device-password'
  const joinerSecretKey = uniqueSecretKey('e2e-md-joiner')
  const joinerSecretValue = 'joiner-device-password-пароль'
  let issued: IssuedIdentityCode

  test.beforeAll(async ({ browser }) => {
    test.setTimeout(120_000)
    target = createSyncTarget('', 'multi-device')

    contextA = await createIsolatedContext(browser)
    contextB = await createIsolatedContext(browser)
    deviceA = await contextA.newPage()
    deviceB = await contextB.newPage()
    await disableVaultIdleLock(deviceB)

    await installSyncRemoteOnPages([deviceA, deviceB], target)
    await connectSyncGenesisDevice(deviceA, target)
    await disableVaultIdleLock(deviceA)
    await disableVaultIdleLock(deviceA)
    await waitForVaultOperationsIdle(deviceA)
    await addSecret(deviceA, genesisSecretKey, genesisSecretValue, target)

    const genesisYaml = await waitForSyncRemoteState(
      target,
      (yaml) =>
        yaml.authPkIds.length >= 1 &&
        yaml.memberPkIds.length >= 1 &&
        yaml.secretIds.length >= 1,
    )
    assertGenesisVaultYaml(genesisYaml)
    expect(genesisYaml.authPkIds).toHaveLength(1)
    expect(genesisYaml.memberPkIds).toHaveLength(1)
  })

  test.afterAll(async () => {
    await deviceA?.close()
    await deviceB?.close()
    await contextA?.close()
    await contextB?.close()
  })

  test('device B redeems an identity code and waits for approval', async () => {
    issued = await issueIdentityEnrollmentCode(deviceA)
    await deviceB.goto(localizeAppLinkForE2e(deviceA, issued.link))
    await expect(deviceB.getByTestId('join-this-device')).toBeVisible({
      timeout: UI_TIMEOUT_MS,
    })
    await redeemIdentityEnrollmentCode(deviceB, issued.passphrase)
  })

  test('device A approves the identity join from Devices', async () => {
    await expectIdentityMembers(deviceA, 2)
    await openVaultPage(deviceA)
  })

  test('device B opens the vault and reads the genesis secret', async () => {
    await openVaultAfterIdentityJoin(deviceB)
    await assertVaultReady(deviceB)

    await waitForSecretOnDevice(deviceB, genesisSecretKey, target)
    const revealed = await revealSecretValue(deviceB, genesisSecretKey)
    expect(revealed).toBe(genesisSecretValue)

    // Opening the vault self-enrolls B with the DEK its identity granted.
    const enrolledYaml = await waitForGithubVaultState(
      target,
      (snapshot) => snapshot.authPkIds.length >= 2,
    )
    expect(enrolledYaml.secretIds).toHaveLength(1)
    expect(new Set(enrolledYaml.authPkIds).size).toBe(2)
  })

  test('both devices can add secrets and see shared vault state', async () => {
    // Both devices have completed enrollment. Bring the writer and reader
    // up to the same frontier, then measure their next real operations.
    await completedSync(deviceA)
    await completedSync(deviceB)
    const idle = new IncrementalSyncRequests(deviceB)
    await completedSync(deviceB)
    idle.expectUnchanged()

    const write = new IncrementalSyncRequests(deviceB)
    const pull = new IncrementalSyncRequests(deviceA)
    await addSecret(deviceB, joinerSecretKey, joinerSecretValue, target)
    write.expectIncremental()
    expect(write.writes).toBeGreaterThan(0)

    const yaml = await waitForGithubVaultState(
      target,
      (snapshot) => snapshot.secretIds.length >= 2,
    )
    expect(yaml.secretIds).toHaveLength(2)

    await assertVaultReady(deviceA)
    await waitForSecretOnDevice(deviceA, joinerSecretKey, target)
    const revealed = await revealSecretValue(deviceA, joinerSecretKey)
    expect(revealed).toBe(joinerSecretValue)
    pull.expectIncremental()
    expect(pull.deltas).toBeGreaterThan(0)
    expect(pull.eventReads).toBeGreaterThan(0)
  })

  async function overlapUploads(
    writeA: () => Promise<void>,
    writeB: () => Promise<void>,
  ) {
    const writers = new Set<Page>()
    const bothReady = Latch.makeUnsafe()
    // Hold each upload before the shared provider stub can observe it. Starting
    // two UI actions together alone can still produce two sequential writes.
    const upload =
      /\/upload\/drive\/v3\/files\?|\/records\/modify\?|\/repos\/[^/]+\/[^/]+\/contents\/|api\.github\.com\/graphql/
    for (const page of [deviceA, deviceB]) {
      await waitForVaultOperationsIdle(page)
      await page.route(upload, async (route) => {
        if (['PUT', 'POST'].includes(route.request().method())) {
          writers.add(page)
          if (writers.size === 2) bothReady.openUnsafe()
          await Effect.runPromise(
            bothReady.await.pipe(Effect.timeout('15 seconds')),
          )
        }
        await route.fallback()
      })
    }
    try {
      await Effect.runPromise(
        Effect.all(
          [Effect.promise(() => writeA()), Effect.promise(() => writeB())],
          { concurrency: 2 },
        ),
      )
      await Effect.runPromise(
        bothReady.await.pipe(Effect.timeout('15 seconds')),
      )
      for (const page of [deviceA, deviceB])
        await waitForVaultOperationsIdle(page)
      expect(writers.size).toBe(2)
    } finally {
      bothReady.openUnsafe()
      for (const page of [deviceA, deviceB]) await page.unroute(upload)
    }
  }

  test('concurrent uploads preserve both branches on both devices', async () => {
    const keyA = uniqueSecretKey('concurrent-a')
    const keyB = uniqueSecretKey('concurrent-b')
    await overlapUploads(
      () => addSecret(deviceA, keyA, 'value-a', target),
      () => addSecret(deviceB, keyB, 'value-b', target),
    )
    const remote = await waitForSyncRemoteState(
      target,
      (state) => state.secretIds.length >= 4,
    )
    expect(new Set(remote.secretIds).size).toBe(4)
    for (const page of [deviceA, deviceB]) {
      await waitForSecretOnDevice(page, keyA, target)
      await waitForSecretOnDevice(page, keyB, target)
      expect(await revealSecretValue(page, keyA)).toBe('value-a')
      expect(await revealSecretValue(page, keyB)).toBe('value-b')
    }
  })

  test('opposite concurrent password decisions preserve both choices until a shared resolution', async () => {
    const left = uniqueSecretKey('edit-a')
    const right = uniqueSecretKey('edit-b')
    const choices = (page: Page) =>
      page.getByRole('button', { name: /^Keep secret_/ })
    async function prepare(page: Page, label: string) {
      await expandSecretRow(page, genesisSecretKey)
      await page
        .getByTestId('secret-row')
        .filter({ hasText: genesisSecretKey })
        .getByTestId('edit-secret-btn')
        .click()
      const form = page.getByTestId('edit-secret-form')
      await form.getByTestId('secret-label').fill(label)
      await form.getByTestId('secret-value').fill('password-' + label)
      return form.getByTestId('save-secret-btn')
    }
    const saveA = await prepare(deviceA, left)
    const saveB = await prepare(deviceB, right)
    await overlapUploads(
      () => saveA.click(),
      () => saveB.click(),
    )
    async function expectConflict(page: Page) {
      await triggerVaultSyncRefresh(page)
      await expect(choices(page)).toHaveCount(2, { timeout: UI_TIMEOUT_MS })
      for (const label of [left, right]) {
        await expect(
          page.getByTestId('secret-row').filter({ hasText: label }),
        ).toBeVisible()
      }
    }
    await expectConflict(deviceA)
    await expectConflict(deviceB)
    const labels = await choices(deviceA).allTextContents()
    expect(new Set(labels).size).toBe(2)
    expect(await choices(deviceB).allTextContents()).toEqual(labels)
    await overlapUploads(
      () => choices(deviceA).first().click(),
      () => choices(deviceB).last().click(),
    )
    await expectConflict(deviceA)
    await expectConflict(deviceB)
    await choices(deviceA).first().click()
    await waitForVaultOperationsIdle(deviceA)
    await triggerVaultSyncRefresh(deviceB)
    const candidates = new RegExp(left + '|' + right)
    for (const page of [deviceA, deviceB]) {
      await expect(choices(page)).toHaveCount(0)
      await expect(
        page.getByTestId('secret-row').filter({ hasText: candidates }),
      ).toHaveCount(1)
    }
    const survivor = (await deviceA
      .getByTestId('secret-row')
      .filter({ hasText: left })
      .isVisible())
      ? left
      : right
    for (const page of [deviceA, deviceB]) {
      expect(await revealSecretValue(page, survivor)).toBe(
        'password-' + survivor,
      )
    }
  })

  test('management keeps sync and devices on their own pages', async () => {
    await openStorageSettings(deviceA)
    await expect(deviceA.getByTestId('storage-providers-section')).toBeVisible()
    await openManagePage(deviceA, ManagePage.Devices)
    await expect(deviceA.getByTestId('storage-providers-section')).toHaveCount(
      0,
    )
    await expect(deviceA.getByTestId('vault-devices-section')).toBeVisible()
    await expandSettingsSection(deviceA, 'devices')
    await expect(deviceA.getByTestId('vault-members-list')).toBeVisible()
    await openVaultPage(deviceA)
    await assertVaultReady(deviceA)
  })

  test('restart resumes an unchanged vault and then only fetches a peer addition', async () => {
    await completedSync(deviceA)
    const idle = await restartAndSync(deviceA)
    idle.expectUnchanged()

    // Leave the application before the peer writes. The old reader cannot
    // consume the delta or advance its checkpoint in the background.
    await disableLoginAutoUnlock(deviceA)
    await deviceA.goto('about:blank')
    const key = uniqueSecretKey('restart-peer')
    await addSecret(deviceB, key, 'peer-value', target)
    const pull = new IncrementalSyncRequests(deviceA)
    await deviceA.goto('/app/')
    await unlockVaultOnLogin(deviceA)
    await completedSync(deviceA)
    expect(await revealSecretValue(deviceA, key)).toBe('peer-value')
    pull.expectIncremental()
    expect(pull.accountChecks).toBeGreaterThan(0)
    expect(pull.deltas).toBeGreaterThan(0)
    expect(pull.eventReads).toBe(1)
    expect(pull.writes).toBe(0)
  })

  test('interrupted event download is retried after restart', async () => {
    await keepVaultIdleLockDisabled(deviceA)
    await waitForVaultSyncIdle(deviceA)
    const key = uniqueSecretKey('interrupted-pull')
    const download = (url: URL) =>
      (url.hostname === 'api.github.com' &&
        url.pathname.includes('/git/blobs/')) ||
      (url.hostname === 'www.googleapis.com' &&
        url.searchParams.get('alt') === 'media')
    let blocked = 0
    await deviceA.route(download, async (route) => {
      blocked++
      await route.abort('failed')
    })
    try {
      await addSecret(deviceB, key, 'retried-value', target)
      await deviceA.getByTestId('vault-sync-refresh-btn').click()
      await expect
        .poll(() => blocked, { timeout: UI_TIMEOUT_MS })
        .toBeGreaterThan(0)
      await waitForVaultSyncIdle(deviceA)
      await expect(
        deviceA.getByTestId('secret-row').filter({ hasText: key }),
      ).toHaveCount(0)
    } finally {
      await deviceA.unroute(download)
    }
    const retry = await restartAndSync(deviceA)
    expect(await revealSecretValue(deviceA, key)).toBe('retried-value')
    retry.expectIncremental()
    expect(retry.eventReads).toBe(1)
    expect(retry.writes).toBe(0)
  })
})

test.describe(`multi-device approve from the vault page (${providerLabel})`, () => {
  test.setTimeout(120_000)

  let deviceA: Page
  let deviceB: Page
  let contextA: BrowserContext
  let contextB: BrowserContext

  test.beforeAll(async ({ browser }) => {
    test.setTimeout(120_000)
    ;({ contextA, contextB, deviceA, deviceB } = await createMultiDevicePair(
      browser,
      'multi-device-banner',
    ))
  })

  test.afterAll(async () => {
    await deviceA?.close()
    await deviceB?.close()
    await contextA?.close()
    await contextB?.close()
  })

  test('an invited app joins and opens the vault without approval', async () => {
    const issued = await issueIdentityEnrollmentCode(deviceA)
    await deviceB.goto(localizeAppLinkForE2e(deviceA, issued.link))
    await redeemIdentityEnrollmentCode(deviceB, issued.passphrase)

    await openVaultAfterIdentityJoin(deviceB)
    await assertVaultReady(deviceB)
    await expectIdentityMembers(deviceA, 2)
  })
})

test.describe(`multi-device join background sync (${providerLabel})`, () => {
  test.setTimeout(120_000)

  let deviceA: Page
  let deviceB: Page
  let contextA: BrowserContext
  let contextB: BrowserContext

  test.beforeAll(async ({ browser }) => {
    test.setTimeout(120_000)
    ;({ contextA, contextB, deviceA, deviceB } = await createMultiDevicePair(
      browser,
      'multi-device-bg',
    ))
  })

  test.afterAll(async () => {
    await deviceA?.close()
    await deviceB?.close()
    await contextA?.close()
    await contextB?.close()
  })

  test('device A picks up an invite join while it refreshes', async () => {
    const issued = await issueIdentityEnrollmentCode(deviceA)
    await openVaultPage(deviceA)
    await deviceB.goto(localizeAppLinkForE2e(deviceA, issued.link))
    await redeemIdentityEnrollmentCode(deviceB, issued.passphrase)

    await expect
      .poll(
        async () =>
          deviceA.evaluate(async () => {
            const control = window.__nookVault?.identityControl
            await control?.syncWithMounts()
            const snapshot = control?.snapshot
            return snapshot ? snapshot.members.length : 0
          }),
        { timeout: NOTIFICATION_TIMEOUT_MS },
      )
      .toBe(2)
  })
})

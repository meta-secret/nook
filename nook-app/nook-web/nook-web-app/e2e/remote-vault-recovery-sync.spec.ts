import { I18N_KEYS } from '../../nook-web-shared/src/generated/i18n-keys'
import { expect, test, type Page } from './fixtures'
import { en as enLocale } from '../tests/fixtures/locales'
import {
  addSecret,
  assertVaultReady,
  connectGithubSyncProviderFromSettings,
  createFirstRunKey,
  nameFirstVault,
  ManagePage,
  openVaultPage,
  openManagePage,
  ENROLLMENT_UNLOCK_TIMEOUT_MS,
  disableLoginAutoUnlock,
  keepVaultIdleLockDisabled,
  reconnectSyncVault,
  revealSecretValue,
  saveApiKeyInVault,
  UI_TIMEOUT_MS,
  uniqueSecretKey,
  waitForLoadedSyncProviders,
  waitForVaultOperationsIdle,
  waitForVaultSyncIdle,
} from './helpers'
import {
  createSyncTarget,
  E2eSyncProviderId,
  resetSyncRemote,
  waitForSyncRemoteState,
  type LocalFileSyncE2eTarget,
} from './sync-provider'

async function connectBackup(page: Page, target: LocalFileSyncE2eTarget) {
  await target.stub.install(page, { accessToken: target.pat })
  await page.goto('/app/')
  await createFirstRunKey(page)
  await page.getByTestId('setup-open-vault').click()
  await nameFirstVault(page, 'Local recovery')
  await page.getByTestId('keyring-protection-toggle').click()
  await page.getByTestId('keyring-protection-action').click()
  const guide = page.getByTestId('setup-guide')
  await guide.getByTestId('provider-option-oauth-file').click()
  await guide
    .getByTestId('guided-inventory-backup')
    .click({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  await guide
    .getByTestId('add-device-skip')
    .click({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  // Skipping the device invite leads to the keyrings; the vault opens there.
  await expect(page.getByTestId('keyrings-workspace')).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  await openVaultPage(page)
  await disableLoginAutoUnlock(page)
  await waitForLoadedSyncProviders(page)
}

function observeDrive(page: Page) {
  const attempts = { reads: 0, writes: new Array<string>() }
  page.on('request', (request) => {
    if (new URL(request.url()).hostname !== 'www.googleapis.com') return
    const method = request.method()
    if (['POST', 'PUT', 'PATCH', 'DELETE'].includes(method)) {
      attempts.writes.push(method)
    }
  })
  page.on('response', (response) => {
    const url = new URL(response.url())
    if (
      url.hostname === 'www.googleapis.com' &&
      ['/drive/v3/files', '/drive/v3/changes'].includes(url.pathname) &&
      response.request().method() === 'GET' &&
      response.ok()
    )
      attempts.reads++
  })
  return attempts
}

async function retryOutbox(page: Page) {
  return page.evaluate(async () => {
    const vault = window.__nookVault
    if (!vault) throw new Error('Expected an unlocked vault')
    const flushed = await vault.runFanOutSyncAfterLocalSave()
    if (flushed.isErr()) return flushed.error.translationKey
    return flushed.value.outboxFlushes.map((flush) => flush.kind)
  })
}

async function manualSync(page: Page) {
  return page.evaluate(async () => {
    const vault = window.__nookVault
    if (!vault) throw new Error('Expected an unlocked vault')
    const result = await vault.manualSync()
    if (result.isErr()) return result.error.translationKey
    return result.value
  })
}

test('retains local secrets and refuses to refill an erased provider after restart', async ({
  page,
}) => {
  const target = createSyncTarget('', 'remote-recovery', E2eSyncProviderId.File)
  await connectBackup(page, target)
  const saved = uniqueSecretKey('backed-up')
  await addSecret(page, saved, 'local-copy', target)
  await waitForVaultOperationsIdle(page)
  expect(target.stub.getKeyringEventFileCount()).toBeGreaterThan(0)
  const published = target.stub.getEventFileCount()
  expect(published).toBeGreaterThan(0)

  // Leave an actual local edit in the durable outbox before the remote loss.
  const pending = uniqueSecretKey('offline')
  target.stub.partitionPage(page)
  await saveApiKeyInVault(page, pending, 'queued-copy')
  await waitForVaultOperationsIdle(page)
  await expect(
    page.getByTestId('secret-row').filter({ hasText: pending }),
  ).toBeVisible()

  expect(target.stub.getEventFileCount()).toBe(published)
  const attempts = observeDrive(page)
  resetSyncRemote(target)
  target.stub.healPage(page)
  await page.reload()
  await keepVaultIdleLockDisabled(page)
  await expect(page.getByTestId('login-gate')).toBeVisible({
    timeout: UI_TIMEOUT_MS,
  })
  await reconnectSyncVault(page)
  await assertVaultReady(page)
  await waitForLoadedSyncProviders(page)
  expect(await revealSecretValue(page, saved)).toBe('local-copy')
  expect(await revealSecretValue(page, pending)).toBe('queued-copy')

  await waitForVaultSyncIdle(page)
  await waitForVaultOperationsIdle(page)
  const beforeRetry = attempts.reads
  expect(await retryOutbox(page)).toBe(I18N_KEYS.AuthStorageSyncFailed)
  expect(attempts.reads).toBeGreaterThan(beforeRetry)
  const beforeRefresh = attempts.reads
  expect(await manualSync(page)).toBe(I18N_KEYS.AuthStorageSyncFailed)
  await expect(page.getByTestId('vault-error')).toContainText(
    enLocale.auth_storage.sync_failed,
  )
  await waitForVaultOperationsIdle(page)
  expect(attempts.reads).toBeGreaterThan(beforeRefresh)
  expect(attempts.writes).toEqual([])
  expect(target.stub.getKeyringEventFileCount()).toBe(0)
  expect(target.stub.getEventFileCount()).toBe(0)

  await openManagePage(page, ManagePage.Sync)
  await waitForVaultSyncIdle(page)
  await waitForVaultOperationsIdle(page)
  page.once('dialog', (dialog) => dialog.accept())
  await page.getByTestId(/^remove-provider-/).click()
  await expect(page.getByTestId('sync-providers-empty')).toBeVisible()

  // Only an explicitly selected, distinct target may receive the retained log.
  const fresh = createSyncTarget(
    '',
    'explicit-recovery',
    E2eSyncProviderId.GitHub,
  )
  if (!fresh.stub)
    throw new Error('Recovery requires an isolated GitHub fixture')
  await fresh.stub.install(page, { repoName: fresh.repoName })
  await connectGithubSyncProviderFromSettings(page, fresh.repoName, fresh.pat)
  await waitForSyncRemoteState(
    fresh,
    (snapshot) => snapshot.secretIds.length === 2,
  )
  expect(fresh.stub.getKeyringEventFileCount()).toBeGreaterThan(0)
  await waitForVaultOperationsIdle(page)
  expect(attempts.writes).toEqual([])
  expect(target.stub.getKeyringEventFileCount()).toBe(0)
  expect(target.stub.getEventFileCount()).toBe(0)
})

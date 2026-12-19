import { enterPassphrase, readGeneratedPassphrase } from './device-passphrase'
import { listLocalVaultEntries } from './local-vault-registry'
import { expect, type Page } from '@playwright/test'
import type { VaultDebugWindow } from '$lib/app/browser-lifecycle'
import { dumpNookLogs } from './app-logs'
import { ENROLLMENT_UNLOCK_TIMEOUT_MS } from './environment'
import { answerPasskeyPromptBeforeJoin } from './keyring-enrollment'
import { readLocalVaultYamlFromIdb, storeIdOfVaultYaml } from './local-sync'
import { revealSecretValue, waitForSecretOnDevice } from './secret-operations'
import { disableVaultIdleLock } from './vault-runtime'
import {
  ManagePage,
  openKeyringsPage,
  openManagePage,
  openVaultPage,
  pressIfReady,
} from './workspace-navigation'

/** The label every e2e recovery passphrase is written down under. */
export const RECOVERY_PASSPHRASE_LABEL = 'Paper in the safe'

/** On the Keys page, add a recovery passphrase: name it, keep Standard,
 * read the words shown once, and type them back. The words are returned
 * as they were written down. */
export async function addRecoveryPassphrase(page: Page): Promise<string> {
  await openManagePage(page, ManagePage.Keys)
  await page.getByTestId('recovery-passphrase-add').click()
  await page
    .getByTestId('recovery-passphrase-label-input')
    .fill(RECOVERY_PASSPHRASE_LABEL)
  await page.getByTestId('recovery-passphrase-strength-choice-standard').click()
  await page.getByTestId('recovery-passphrase-generate').click()
  const words = page.getByTestId('recovery-passphrase-words')
  await expect
    .poll(() => words.isVisible(), { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
    .toBe(true)
  const written = await readGeneratedPassphrase(words)
  expect(written.split('-').length).toBe(4)
  await page.getByTestId('recovery-passphrase-written').click()
  await expect.poll(() => words.count()).toBe(0)
  await enterPassphrase(
    page.getByTestId('recovery-passphrase-confirm-words'),
    written,
  )
  await page.getByTestId('recovery-passphrase-confirm').click()
  await expect
    .poll(
      async () =>
        (await page.getByTestId('recovery-passphrase').innerText()).includes(
          RECOVERY_PASSPHRASE_LABEL,
        ),
      { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS },
    )
    .toBe(true)
  return written
}

/** Sync now on the Devices page puts the keyring's log, the passphrase in
 * it, on its sync provider. */
export async function syncKeyringNow(page: Page): Promise<void> {
  await openManagePage(page, ManagePage.Devices)
  const syncNow = page.getByTestId('keyring-sync-now-btn')
  await expect(syncNow).toBeEnabled({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  await syncNow.click()
  await expect(syncNow).toBeEnabled({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
}

/** One Simple vault of a keyring and the secret it keeps. */
export type KeptVault = {
  readonly storeId: string
  readonly key: string
  readonly value: string
}

/** The store id of the vault open on this browser. */
export async function openStoreId(page: Page): Promise<string> {
  return storeIdOfVaultYaml(await readLocalVaultYamlFromIdb(page))
}

/** The store id of the vault open on this browser, or none right after a
 * recovery, which opens no vault by itself. */
async function openStoreIdOrNone(device: Page): Promise<string> {
  const yaml = await readLocalVaultYamlFromIdb(device)
  switch (yaml) {
    case '':
      return ''
    default:
      return storeIdOfVaultYaml(yaml)
  }
}

/** Save this signed backup grant, or open its already-held, verified local copy. */
export async function openGrantedBackup(
  page: Page,
  storeId: string,
): Promise<void> {
  const save = page.getByTestId('receiver-save-offline')
  const open = page.getByTestId('receiver-open-vault')
  await expect(save.or(open)).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  const choices = page.getByTestId('receiver-vault-choice')
  if (await choices.isVisible()) {
    await choices.locator(`input[value="${storeId}"]`).check()
  }
  const hasCopy = async () =>
    (await listLocalVaultEntries(page)).some(
      (entry) => entry.store_id === storeId,
    )
  if (!(await hasCopy())) {
    await expect(
      page.getByTestId('receiver-steps').locator('[aria-current="step"]'),
    ).toContainText('Sync vault')
    await expect(open).toHaveCount(0)
    await expect(save).toBeEnabled()
    await save.click()
  }
  await expect(open).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  await expect.poll(hasCopy).toBe(true)
  await expect(
    page.getByTestId('receiver-steps').getByRole('listitem').last(),
  ).toContainText('Vault ready')
  await open.click()
  await expect(page.getByTestId('vault-panel')).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  await expect
    .poll(() => openStoreIdOrNone(page), {
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    .toBe(storeId)
}

/** Open one of the keyring's vaults from its row on the hub: one this
 * browser holds unlocks and opens from its panel; one only granted to it
 * opens from the keyring's provider as its row is picked, then from its
 * panel. */
async function openKeyringVault(device: Page, storeId: string): Promise<void> {
  await openKeyringsPage(device)
  const row = device.locator(
    `[data-testid="keyring-vault-row"][data-store-id="${storeId}"]`,
  )
  await expect(row).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  const controls = [
    device.getByTestId('vault-panel-unlock'),
    device.getByTestId('vault-panel-open'),
  ]
  // Selecting a vault this browser holds switches to it locked, so the
  // vault is open only once its unlocked panel or page shows.
  const unlocked = device
    .getByTestId('vault-panel-open')
    .or(device.getByTestId('vault-panel'))
    .first()
  try {
    await expect
      .poll(
        async () => {
          if (
            (await openStoreIdOrNone(device)) === storeId &&
            (await unlocked.isVisible())
          )
            return 'open'
          // Picking the row opens a vault not on this browser; an open that
          // failed (its vault not at the provider yet) closes the row, and
          // it is picked again, as a person would.
          if ((await row.getAttribute('aria-expanded')) !== 'true') {
            await pressIfReady(row)
            return 'waiting'
          }
          for (const control of controls) {
            if (await pressIfReady(control)) break
          }
          return 'waiting'
        },
        { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS },
      )
      .toBe('open')
  } catch (error) {
    await reportRecoveredDevice(device, 'openKeyringVault')
    throw error
  }
}

/** Print a recovered browser's state, page, and app logs. The fixture
 * reports the first browser only; a recovered one closes with its isolated
 * context, so its state is printed here when a step on it fails. */
export async function reportRecoveredDevice(
  device: Page,
  step: string,
): Promise<void> {
  const state = await device.evaluate(() => {
    const vault = (window as VaultDebugWindow).__nookVault
    return JSON.stringify({
      path: window.location.pathname,
      section: vault?.workspaceSection,
      active: vault?.activeVault,
      panel: vault?.vaultPanelStoreId,
      error: vault?.errorMsg,
    })
  })
  console.log(`[${step}] recovered device: ${state}`)
  // Recovery inputs may still contain the generated passphrase.
  await dumpNookLogs(device, step)
}

/** Open one of the keyring's vaults and read its secret. */
export async function readSecretOfVault(
  device: Page,
  kept: KeptVault,
): Promise<string> {
  try {
    // A completed recovery already opened this exact vault on its receiver.
    // Only navigate through its keyring when opening a different stored grant.
    if (
      (await openStoreIdOrNone(device)) !== kept.storeId ||
      !(await device.getByTestId('vault-panel').isVisible())
    ) {
      await openKeyringVault(device, kept.storeId)
      await openVaultPage(device)
    }
    expect(await openStoreIdOrNone(device)).toBe(kept.storeId)
    await disableVaultIdleLock(device)
    await waitForSecretOnDevice(device, kept.key)
    return await revealSecretValue(device, kept.key)
  } catch (error) {
    await reportRecoveredDevice(device, `readSecretOfVault ${kept.storeId}`)
    throw error
  }
}

/** On the recovery screen, the keyring offers its passkey, words, and
 * devices. Recovering with its words makes this browser's key first. */
export async function recoverListedKeyringWithWords(
  device: Page,
  kept: KeptVault,
  words: string,
): Promise<void> {
  try {
    const card = device.locator(
      `[data-testid="provider-keyring"][data-store-ids~="${kept.storeId}"]`,
    )
    await expect(card).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
    await expect(card.locator('[data-lead="true"]')).toHaveAttribute(
      'data-decision',
      'addToBrowser',
    )
    const decisions = card.getByTestId('provider-keyring-decision')
    await expect(decisions).toHaveCount(3)
    expect(
      await decisions.evaluateAll((buttons) =>
        buttons.map((button) => button.getAttribute('data-decision')),
      ),
    ).toEqual(['addToBrowser', 'recoverWithPassphrase', 'askToJoin'])
    const passphrase = card.locator(
      '[data-testid="provider-keyring-decision"][data-decision="recoverWithPassphrase"]',
    )
    await expect(passphrase).toBeVisible()
    await passphrase.press('Enter')
    const recovery = device.getByTestId('keyring-recovery-words')
    await answerPasskeyPromptBeforeJoin(device, recovery)
    await expect(recovery).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(
      device.getByTestId('first-run-recover-passphrase-label'),
    ).toContainText(RECOVERY_PASSPHRASE_LABEL, {
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await enterPassphrase(device.getByTestId('first-run-recover-words'), words)
    await device.getByTestId('first-run-recover-submit').click()
    await expect
      .poll(() => recovery.count(), {
        timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
      })
      .toBe(0)
    await openGrantedBackup(device, kept.storeId)
  } catch (error) {
    await reportRecoveredDevice(device, 'recoverListedKeyringWithWords')
    throw error
  }
}

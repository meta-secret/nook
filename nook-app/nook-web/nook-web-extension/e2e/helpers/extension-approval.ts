import { expect, type Page, type Worker } from '@playwright/test'
import { hasPairingReceipt } from './extension-pairing-storage'
import {
  createFirstRunKey,
  nameFirstVault,
} from '../../../nook-web-app/e2e/helpers/vault-setup'

/** A fresh website protects its own device and explicitly creates a local
 * vault before asking to pair. Consent takes the place of the vault panel. */
export async function createWebsiteIdentityForConnect(
  vaultPage: Page,
  vaultName: string,
): Promise<void> {
  await createFirstRunKey(vaultPage)
  const consent = vaultPage.getByTestId('extension-connect-consent')
  await expect(consent).toHaveCount(0)
  await vaultPage.getByTestId('setup-open-vault').click()
  await nameFirstVault(vaultPage, vaultName)
  await expect(consent).toBeVisible({ timeout: 30_000 })
}

export type ExtensionPairingReceipt = {
  readonly vaultPage: Page
  readonly worker: Worker
  readonly vaultName: string
}

/** Approval has two independent witnesses: the website closes the consent
 * without an error and the companion persists its named vault receipt. */
export async function waitForExtensionPairingReady(
  request: ExtensionPairingReceipt,
): Promise<void> {
  const { vaultPage } = request
  const consent = vaultPage.getByTestId('extension-connect-consent')
  const notice = consent
    .getByRole('alert')
    .or(consent.getByTestId('extension-connect-approved'))
    .filter({ visible: true })
    .first()
  const delivered = vaultPage.locator(
    'body:not(:has([data-testid="extension-connect-consent"]))',
  )
  const outcome = delivered.or(notice).filter({ visible: true }).first()
  const progress = consent.getByTestId('extension-connect-progress')
  await expect(outcome.or(progress).first()).toBeVisible({
    timeout: APPROVE_READY_TIMEOUT_MS,
  })
  // Once the real signer is working, its progress spans grant persistence and
  // delivery. The outer scenario still bounds that operation.
  await progress.waitFor({ state: 'hidden', timeout: 0 })
  await expect(outcome).toBeVisible({
    timeout: APPROVE_READY_TIMEOUT_MS,
  })
  if (await notice.isVisible()) {
    const reason = await notice.getAttribute(
      'data-extension-pairing-rejection-reason',
    )
    throw new Error(
      [await notice.innerText(), reason].filter(Boolean).join(' — '),
    )
  }
  await expect
    .poll(() => hasPairingReceipt(request), {
      timeout: APPROVE_READY_TIMEOUT_MS,
    })
    .toBe(true)
}

/**
 * A vault created while pairing is the browser's first vault; setup ends on
 * the identities hub, which renders no authenticated vault shell. The open
 * vault's row on its card shows that setup has finished.
 */
export async function leaveFirstRunReady(vaultPage: Page): Promise<void> {
  const shell = vaultPage.getByTestId('authenticated-shell')
  const openRow = vaultPage.locator(
    '[data-testid="identity-vault-row"][data-state="open"]',
  )
  await expect(shell.or(openRow).filter({ visible: true }).first()).toBeVisible(
    { timeout: 30_000 },
  )
}

/** The consent enables Approve only once its vault is ready, which takes a
 * loaded CI runner longer than an action's default wait. */
const APPROVE_READY_TIMEOUT_MS = 45_000

/** Approve the extension's connect request once the consent can continue. */
export async function approveExtensionConnect(vaultPage: Page): Promise<void> {
  const approve = vaultPage.getByTestId('approve-extension-device-btn')
  // A real click waits for the button to be enabled, stationary and under
  // the pointer after scrolling, all within the same consent deadline.
  await approve.click({ timeout: APPROVE_READY_TIMEOUT_MS })
}

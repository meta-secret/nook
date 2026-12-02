import { expect, type Page, type Worker } from '@playwright/test'
import { hasPairingReceipt } from './extension-pairing-storage'
import { nameFirstVault } from '../../../nook-web-app/e2e/helpers/vault-setup'

/**
 * A connect page on a browser without a keyring runs the website's own first
 * run: Create identity, then the website's own passkey makes its key (the
 * protect step, or the overlay elsewhere, asks for it). The keyring is kept
 * on this browser and named, with its first vault under the given name. The
 * extension never lends its key; the consent that follows approves the
 * extension as another app of that keyring.
 */
export async function createWebsiteIdentityForConnect(
  vaultPage: Page,
  vaultName: string,
): Promise<void> {
  await vaultPage.getByTestId('first-run-create-identity-btn').click()
  const protect = vaultPage
    .getByTestId('first-run-protect-step')
    .or(vaultPage.getByTestId('passkey-auth-overlay'))
  const consent = vaultPage.getByTestId('extension-connect-consent')
  await expect(
    protect.or(consent).filter({ visible: true }).first(),
  ).toBeVisible({ timeout: 30_000 })
  if (!(await consent.isVisible())) {
    const createChoice = vaultPage.getByTestId(
      'device-protection-create-new-choice',
    )
    if (await createChoice.isVisible()) await createChoice.click()
    await vaultPage.getByTestId('device-protection-setup-btn').click()
  }
  const vaultStep = vaultPage.getByTestId('first-run-vault-step')
  await expect(
    vaultStep.or(consent).filter({ visible: true }).first(),
  ).toBeVisible({ timeout: 30_000 })
  if (await vaultStep.isVisible()) await nameFirstVault(vaultPage, vaultName)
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
  const { vaultPage, vaultName } = request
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
  if (await vaultPage.getByTestId('first-run-vault-step').isVisible()) {
    await nameFirstVault(vaultPage, vaultName)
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
  await expect(
    shell
      .or(openRow)
      .or(vaultPage.getByTestId('setup-open-vault'))
      .filter({ visible: true })
      .first(),
  ).toBeVisible({ timeout: 30_000 })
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

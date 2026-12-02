import { expect, type Locator, type Page } from '@playwright/test'
import { ENROLLMENT_UNLOCK_TIMEOUT_MS, UI_TIMEOUT_MS } from './environment'
import { keepVaultIdleLockDisabled } from './device-enrollment'
import { disableVaultIdleLock, waitForVaultUnlocked } from './vault-runtime'
import { ManagePage, openManagePage } from './workspace-navigation'
import {
  localizeAppLinkForE2e,
  openOnboardDevicePanel,
  submitOnboardEnrollmentCode,
} from './onboard-invite'
import { answerPasskeyPrompt } from './vault-setup'
import { waitForVaultInitialized } from './settings-auth'

/** One-time passphrase e2e members share with an identity enrollment code. */
export const E2E_IDENTITY_PASSPHRASE = 'e2e-identity-passphrase'

/** Identity code a member issued on the Devices page. */
export type IssuedIdentityCode = {
  readonly link: string
  readonly passphrase: string
}

/** Issue an identity enrollment code from the add-device flow. */
export async function issueIdentityEnrollmentCode(
  page: Page,
  passphrase = E2E_IDENTITY_PASSPHRASE,
): Promise<IssuedIdentityCode> {
  await openOnboardDevicePanel(page)
  const field = await submitOnboardEnrollmentCode(page, passphrase)
  const link = (await field.inputValue()).trim()
  expect(link.includes('#enroll=')).toBe(true)
  return { link, passphrase }
}

/** A browser that has no key yet makes it when the join asks, before the
 * join goes on; one that has a key goes straight to the outcome. */
export async function answerPasskeyPromptBeforeJoin(
  page: Page,
  outcome: Locator,
): Promise<void> {
  const prompt = page
    .getByTestId('passkey-auth-overlay')
    .or(page.getByTestId('device-protection-gate'))
    .filter({ visible: true })
    .first()
  await expect(
    prompt.or(outcome).filter({ visible: true }).first(),
  ).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  if (await prompt.isVisible()) await answerPasskeyPrompt(page)
}

/** Grant this receiver device protection before it can inspect a passphrase. */
export async function protectInvitedDevice(page: Page): Promise<void> {
  const protect = page.getByTestId('receiver-protect-device')
  const passphrase = page.getByTestId('enrollment-password-input')
  await expect(
    protect.or(passphrase).filter({ visible: true }).first(),
  ).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  if (await protect.isVisible()) {
    await protect.click()
    await expect(page.getByTestId('device-protection-gate')).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await answerPasskeyPrompt(page)
  }
  await expect(passphrase).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
}

/** Unlock the invite's sealed cloud details using the one-time passphrase. */
export async function unlockInviteForCloud(
  page: Page,
  passphrase: string,
): Promise<void> {
  const receiver = page.getByTestId('join-this-device')
  await expect(receiver).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  await protectInvitedDevice(page)
  await receiver.getByTestId('enrollment-password-input').fill(passphrase)
  await receiver.getByTestId('submit-enrollment-code-btn').click()
  await answerPasskeyPromptBeforeJoin(
    page,
    page
      .getByTestId('receiver-connect-cloud')
      .or(page.getByTestId('vault-error'))
      .filter({ visible: true })
      .first(),
  )
}

/** Approve the invited cloud connection and wait for admission or a real error. */
export async function connectInvitedCloud(
  page: Page,
  outcome: Locator,
): Promise<void> {
  const cloud = page.getByTestId('receiver-connect-cloud')
  const stored = cloud.getByTestId('submit-enrollment-code-btn')
  const signIn = cloud.getByTestId('join-google-sign-in')
  await expect(stored.or(signIn).filter({ visible: true }).first()).toBeVisible(
    { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS },
  )
  const connect = (await stored.isVisible()) ? stored : signIn
  await expect(connect).toBeEnabled({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  await connect.click()
  await answerPasskeyPromptBeforeJoin(page, outcome)
  await expect(outcome).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
}

/** Redeem the code; saving the granted vault is a subsequent, explicit action. */
export async function redeemIdentityEnrollmentCode(
  page: Page,
  passphrase: string,
): Promise<void> {
  await unlockInviteForCloud(page, passphrase)
  await connectInvitedCloud(page, page.getByTestId('receiver-save-offline'))
}

/** A member syncs its identity log until the invited app shows among its
 * devices. No member approves the join. */
export async function expectIdentityMembers(
  page: Page,
  expectedMembers: number,
): Promise<void> {
  await openManagePage(page, ManagePage.Devices)
  const rows = page.getByTestId('vault-member-row')
  if ((await rows.count()) !== expectedMembers) {
    await page.getByTestId('identity-sync-now-btn').click({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
  }
  await expect(rows).toHaveCount(expectedMembers, {
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
}

/** Save the granted vault locally, then open that copy. */
export async function openVaultAfterIdentityJoin(page: Page): Promise<void> {
  await keepVaultIdleLockDisabled(page)
  const save = page.getByTestId('receiver-save-offline')
  await expect(save).toBeEnabled({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  await save.click()
  const open = page.getByTestId('receiver-open-vault')
  const syncing = page.getByTestId('receiver-sync-status')
  const error = page.getByTestId('receiver-offline-copy').getByRole('alert')
  await expect(
    syncing.or(open).or(error).filter({ visible: true }).first(),
  ).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  // Downloading and persisting a granted vault is a single explicit operation.
  // Its progress ends at either the saved copy or an error.
  await expect(syncing).toBeHidden({ timeout: 0 })
  expect(await error.isVisible(), 'Saving the admitted vault failed').toBe(
    false,
  )
  await expect(open).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  await open.click()
  await waitForVaultUnlocked(page, ENROLLMENT_UNLOCK_TIMEOUT_MS)
  await disableVaultIdleLock(page)
}

/** Open a grant approved through cloud recovery on the existing identity's card. */
export async function openRecoveredVaultFromCard(
  page: Page,
  storeId: string,
): Promise<void> {
  await keepVaultIdleLockDisabled(page)
  const granted = page.locator(
    `[data-testid="identity-vault-row"][data-store-id="${storeId}"][data-state="unavailable"]`,
  )
  await expect(granted).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  await granted.click()
  const open = page.getByTestId('vault-panel-open')
  const failure = page.getByTestId('vault-error')
  await expect(open.or(failure).filter({ visible: true }).first()).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  expect(await failure.allTextContents()).toEqual([])
  await expect(open).toBeEnabled({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  await open.click()
  await waitForVaultUnlocked(page, ENROLLMENT_UNLOCK_TIMEOUT_MS)
  await disableVaultIdleLock(page)
}

/** Named values required by `joinIdentityThroughCode`. */
export type IdentityJoinThroughCode = {
  readonly member: Page
  readonly joiner: Page
  readonly expectedMembers: number
}

/**
 * Join a fresh app to the member's identity: issue a code, redeem it on the
 * fresh joiner, which signs itself in and opens its granted vault. The issuing
 * member verifies the signed roster on its Devices page.
 */
export async function joinIdentityThroughCode({
  member,
  joiner,
  expectedMembers,
}: IdentityJoinThroughCode): Promise<void> {
  const issued = await issueIdentityEnrollmentCode(member)
  await Promise.all([
    joiner.goto(localizeAppLinkForE2e(member, issued.link)),
    openManagePage(member, ManagePage.Devices),
  ])
  await waitForVaultInitialized(joiner)
  await expect(joiner.getByTestId('join-this-device')).toBeVisible({
    timeout: UI_TIMEOUT_MS,
  })
  await redeemIdentityEnrollmentCode(joiner, issued.passphrase)
  // Redemption has published the membership. Each browser now reads its own view.
  await Promise.all([
    openVaultAfterIdentityJoin(joiner),
    expectIdentityMembers(member, expectedMembers),
  ])
}

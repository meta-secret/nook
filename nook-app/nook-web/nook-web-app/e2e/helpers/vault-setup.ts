import { expect, type Locator, type Page } from '@playwright/test'
import { ENROLLMENT_UNLOCK_TIMEOUT_MS } from './environment'
import { unlockVaultOnLogin, waitForVaultInitialized } from './settings-auth'
import {
  disableVaultIdleLock,
  waitForStorageChainIdle,
  waitForVaultAppMount,
} from './vault-runtime'
import { openVaultPage, showKeyringCards } from './workspace-navigation'
import { VaultWorkspace } from './vault-workspace'

/** Open the setup panel without invoking a credential ceremony. */
export async function openPasskeyOptions(page: Page): Promise<void> {
  const form = page.getByTestId('device-protection-enrollment-form')
  const options = form.getByTestId('device-protection-options-toggle')
  await expect(options).toBeEnabled({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  await options.click()
  await expect(
    page.getByTestId('setup-actions').getByTestId('device-protection-options'),
  ).toBeVisible()
}

export async function openReturningVaultRoutes(page: Page): Promise<void> {
  const routes = page.getByTestId('returning-vault-routes')
  if (await routes.isVisible()) return
  const entry = page.getByTestId('welcome-returning')
  await expect(entry).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  await expect(entry).toBeEnabled({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  await entry.click()
  await expect(
    page.getByTestId('setup-actions').getByTestId('welcome-existing-routes'),
  ).toBeVisible()
  await expect(routes).toBeVisible()
}

export async function openLoginProviderSetup(page: Page) {
  if (await page.getByTestId('provider-picker-list').isVisible()) {
    return
  }

  const connectBtn = page.getByTestId('login-connect-storage-btn')
  const legacyLink = page.getByTestId('login-use-storage-provider-link')
  const addBtn = page.getByTestId('add-provider-btn')
  const providerSetup = page.getByTestId('login-provider-setup')
  const welcome = page.getByTestId('welcome-returning')
  const providerEntryPoint = welcome
    .or(connectBtn)
    .or(legacyLink)
    .or(addBtn)
    .or(providerSetup)
    .or(page.getByTestId('provider-picker-list'))

  await expect(providerEntryPoint.first()).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })

  if (await page.getByTestId('provider-picker-list').isVisible()) {
    return
  }

  if (await providerSetup.isVisible()) {
    await expect(page.getByTestId('provider-picker-list')).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    return
  }

  if (await welcome.isVisible()) {
    await openReturningVaultRoutes(page)
    await connectBtn.click()
  } else if (await connectBtn.isVisible()) {
    await connectBtn.click()
  } else if (await legacyLink.isVisible()) {
    await legacyLink.click()
  } else {
    await addBtn.click()
  }

  await expect(page.getByTestId('provider-picker-list')).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
}

/**
 * A vault is created from a keyring: the first-keyring card shows the
 * setup directly, and a keyring without vaults opens it from its card's
 * New vault row.
 */
export async function openFirstVaultSetup(page: Page) {
  const chooser = page.getByTestId('login-create-vault-chooser')
  const newVaultRow = page.getByTestId('keyring-new-vault')
  await expect(chooser.or(newVaultRow).first()).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  if (!(await chooser.isVisible()) && (await newVaultRow.isVisible())) {
    await newVaultRow.click()
  }
}

/** The open vault's row on its keyring card. The first-run setup renders
 * inside the keyrings hub and the cards follow it, so the row, not the
 * hub, shows that setup has finished. */
export function openVaultRow(page: Page): Locator {
  return page.locator(VaultWorkspace.current.openRow)
}

/** Fresh browsers show the enrollment action without an intermediate step. */
export async function openFirstRunProtection(page: Page) {
  const start = page.getByTestId('first-vault-start')
  await expect(start.getByTestId('device-protection-setup-btn')).toBeEnabled({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
}

/** Recover a legacy Standard identity on a fresh /app/ page. New High
 * enrollments never recreate a member key from the same credential. */
export async function seedStandardDevice(page: Page): Promise<void> {
  await openFirstRunProtection(page)
  await page.evaluate(async () => {
    const vault = window.__nookVault
    if (!vault) throw new Error('Vault runtime is not exposed')
    const recovered = await vault.enqueueStorage(async () => {
      const manager = vault.admitManager()
      if (manager.isOk()) {
        await manager.value.recover_device_protection_with_passkey(
          location.hostname,
        )
      }
      return manager
    })
    if (recovered.isErr()) throw new Error(recovered.error.translationKey)
  })
}

/** Open the explicit creation confirmation in a standalone gate. */
export async function revealDeviceProtectionCreateWorkflow(page: Page) {
  const createChoice = page.getByTestId('device-protection-create-new-choice')
  if (
    (await createChoice.isVisible()) &&
    (await createChoice.getAttribute('aria-expanded')) !== 'true'
  ) {
    await createChoice.click({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  }
  await expect(
    page.getByTestId('device-protection-create-workflow'),
  ).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
}

/** Answer the passkey prompt on screen: a browser without a key makes one
 * (first run's passkey step, or the overlay elsewhere); one with a key
 * unlocks it. */
export async function answerPasskeyPrompt(page: Page): Promise<void> {
  const createChoice = page.getByTestId('device-protection-create-new-choice')
  if (
    (await createChoice.isVisible()) &&
    (await createChoice.getAttribute('aria-expanded')) !== 'true'
  ) {
    await createChoice.click({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  }
  const setupBtn = page.getByTestId('device-protection-setup-btn')
  const unlockBtn = page.getByTestId('device-protection-unlock-btn')
  if (await setupBtn.isVisible()) {
    await setupBtn.click({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  } else if (await unlockBtn.isVisible()) {
    await unlockBtn.click({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  }
}

/** Leave the browser extension step that follows protection: skip the
 * install, or continue past an installed extension. Storage comes next. */
export async function passExtensionStep(page: Page): Promise<void> {
  await expect(page.getByTestId('first-run-extension-step')).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  await page.getByTestId('setup-extension-continue').click()
  await expect(page.getByTestId('first-run-storage-step')).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
}

/** Protect a fresh browser and pass the extension step. Storage and vault
 * creation remain undecided. */
export async function createFirstRunKey(page: Page): Promise<void> {
  await openFirstRunProtection(page)
  await page.getByTestId('device-protection-setup-btn').click()
  await passExtensionStep(page)
}

/** Name the offline vault on a newly protected device. */
export async function nameFirstVault(
  page: Page,
  vaultName: string,
): Promise<void> {
  const vaultStep = page.getByTestId('first-run-vault-step')
  await expect(vaultStep).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  await vaultStep
    .getByTestId('login-vault-name-input')
    .fill(vaultName, { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  const submit = vaultStep.getByTestId('login-create-device-vault-btn')
  await submit.click({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  // The valid form disables Create while its native save runs. Success leaves
  // the form, while failure re-enables it. The test deadline bounds both paths.
  await submit.and(page.locator(':disabled')).waitFor({
    state: 'hidden',
    timeout: 0,
  })
}

export async function createFirstLocalVault(
  page: Page,
  vaultName: string,
  workspace = VaultWorkspace.current,
): Promise<void> {
  await page.getByTestId('setup-open-vault').click()
  await nameFirstVault(page, vaultName)
  await expect(page.locator(workspace.openRow)).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  await openVaultPage(page, workspace)
}

/** Explicitly create in the selected cloud after discovery has completed. */
export async function createFirstCloudVault(
  page: Page,
  vaultName: string,
): Promise<void> {
  await page.getByTestId('guided-inventory-backup').click()
  await page.getByTestId('login-vault-name-input').fill(vaultName)
  await page.getByTestId('guided-create-cloud-vault').click()
}

/** A deliberately established vaultless keyring differs from an installation
 * still choosing storage. Establish it with the normal signed naming command. */
export async function keepKeyringWithoutVault(page: Page): Promise<Locator> {
  await page.goto('/app/')
  await createFirstRunKey(page)
  return establishVaultlessKeyring(page)
}

/** Commit the unlocked keyring and reopen it from its card. */
export async function establishVaultlessKeyring(page: Page): Promise<Locator> {
  await page.evaluate(async () => {
    const vault = window.__nookVault
    if (!vault) throw new Error('Vault runtime is not exposed')
    // The unlocked dashboard can still be reading the keyring snapshot.
    // Queue naming with that read, as first-run setup does.
    const named = await vault.enqueueStorage(async () => {
      const manager = vault.admitManager()
      if (manager.isOk()) await manager.value.name_fresh_keyring('Personal')
      return manager
    })
    if (named.isErr()) throw new Error(named.error.translationKey)
  })
  // Reopen as a locked device so the fixture exercises explicit authorization.
  await page.evaluate(() =>
    localStorage.setItem('nook_e2e_manual_passkey', 'true'),
  )
  // A keyring with no vault can be managed through its own address.
  await page.goto('/identities')
  return unlockVaultlessKeyring(page)
}

/** Unlock the existing keyring from its card, leaving its first vault uncreated. */
export async function unlockVaultlessKeyring(page: Page): Promise<Locator> {
  await waitForVaultInitialized(page)
  await showKeyringCards(page)
  const card = page.getByTestId('keyring-card')
  await expect(card).toHaveAttribute('data-status', 'locked')
  await card.getByTestId('keyring-unlock').click()
  await expect(card).toHaveAttribute('data-status', 'unlocked', {
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  return card
}

/** Complete first run when needed and wait for the created vault before navigation. */
async function waitForFirstVault(
  page: Page,
  vaultName: string,
  readySurface: Locator,
): Promise<void> {
  const firstVault = page.getByTestId('first-run-vault-step')
  const storage = page.getByTestId('first-run-storage-step')
  const extension = page.getByTestId('first-run-extension-step')
  await expect(
    firstVault
      .or(readySurface)
      .or(storage)
      .or(extension)
      .filter({ visible: true })
      .first(),
  ).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  if (await extension.isVisible()) await passExtensionStep(page)
  if (await storage.isVisible()) await createFirstLocalVault(page, vaultName)
  else if (await firstVault.isVisible()) await nameFirstVault(page, vaultName)
  await expect(readySurface).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
}

/** Name the offline vault when setup asks, then open it. */
export async function expectFirstVaultOpen(
  page: Page,
  vaultName = 'Test vault',
): Promise<void> {
  const vaultPanel = page.getByTestId('vault-panel')
  const ready = vaultPanel.or(openVaultRow(page)).first()
  await waitForFirstVault(page, vaultName, ready)
  // The e2e idle lock is 2.5 s: under load it can lock the new vault before
  // the keyrings page leads into it.
  await disableVaultIdleLock(page)
  await openVaultPage(page)
}

export async function createLocalVaultOnLogin(
  page: Page,
  vaultName = 'Test vault',
  readyTestId = 'vault-panel',
) {
  await openFirstVaultSetup(page)
  const chooser = page.getByTestId('login-create-vault-chooser')
  await expect(chooser).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })

  // Fresh setup protects the device before naming its offline vault.
  // A browser that already has a keyring names its next vault immediately.
  const enroll = chooser.getByTestId('device-protection-setup-btn')
  const resume = page.locator(VaultWorkspace.current.selectors.firstRun)
  const nameInput = page.getByTestId('login-vault-name-input')
  await expect(enroll.or(resume).or(nameInput).first()).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  if (await enroll.isVisible()) {
    await enroll.click()
  } else if (await resume.isVisible()) {
    await resume.click()
  } else {
    await expect(nameInput).toBeEnabled({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await nameInput.fill(vaultName, { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
    const createButton = page.getByTestId('login-create-device-vault-btn')
    await expect(createButton).toBeEnabled({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await createButton.click({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  }

  // A resumed setup or another vault may still require an unlock.
  const passkeyOverlay = page
    .getByTestId('passkey-auth-overlay')
    .or(page.getByTestId('first-run-protect-step'))
  const readySurface = page.getByTestId(readyTestId)
  const firstVault = page.getByTestId('first-run-vault-step')
  const vaultError = page.getByTestId('vault-error')
  await expect(
    passkeyOverlay
      .or(readySurface)
      .or(firstVault)
      .or(page.getByTestId('first-run-storage-step'))
      .or(page.getByTestId('first-run-extension-step'))
      .or(vaultError)
      .filter({ visible: true })
      .first(),
  ).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  if (await vaultError.isVisible()) {
    throw new Error(
      `Local vault creation failed: ${await vaultError.innerText()}`,
    )
  }
  if (await passkeyOverlay.isVisible()) await answerPasskeyPrompt(page)

  await waitForFirstVault(
    page,
    vaultName,
    readySurface.or(openVaultRow(page)).first(),
  )
  // The vault exists now: keep the 2.5 s e2e idle lock from locking it while
  // the keyrings page leads into it.
  await disableVaultIdleLock(page)
  if (readyTestId === 'vault-panel' || readyTestId === 'authenticated-shell')
    await openVaultPage(page)
  await expect(readySurface).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  await disableVaultIdleLock(page)
  await expect
    .poll(
      () =>
        page.evaluate(
          () =>
            !(
              window as Window & {
                __nookVault?: { isVerifying?: boolean }
              }
            ).__nookVault?.isVerifying,
        ),
      { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS },
    )
    .toBe(true)
  await waitForStorageChainIdle(page)
  await disableVaultIdleLock(page)
}

export async function connectLocalVault(page: Page) {
  await page.goto('/app/')
  await waitForVaultAppMount(page)
  await expect(
    page.getByTestId('vault-panel').or(page.getByTestId('login-gate')),
  ).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })

  if (await page.getByTestId('vault-panel').isVisible()) {
    await disableVaultIdleLock(page)
    return
  }

  const chooser = page.getByTestId('login-create-vault-chooser')
  const newVaultRow = page.getByTestId('keyring-new-vault')
  const vaultRow = page.locator(
    '[data-testid="keyring-vault-row"][data-state="available"], [data-testid="login-vault-option"]',
  )
  // The first-vault setup appears once the keyring cards have loaded, so
  // wait for a settled login state before choosing between create and unlock.
  await expect(
    chooser
      .or(newVaultRow)
      .or(vaultRow)
      .or(page.getByTestId('vault-panel'))
      .first(),
  ).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  if (await page.getByTestId('vault-panel').isVisible()) {
    await disableVaultIdleLock(page)
    return
  }
  // A card that lists a vault unlocks it; its New vault row is not a first run.
  if (
    !(await vaultRow.first().isVisible()) &&
    ((await chooser.isVisible()) || (await newVaultRow.isVisible()))
  ) {
    await createLocalVaultOnLogin(page)
    return
  }

  await unlockVaultOnLogin(page)
  await expect(page.getByTestId('vault-panel')).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  await disableVaultIdleLock(page)
}

export const BIP39_WORDLIST_ROUTE = '**/bip-0039/english.txt'

/** Valid BIP-39 test mnemonic (12 words). */
export const BIP39_SAMPLE_WORDS = [
  'abandon',
  'abandon',
  'abandon',
  'abandon',
  'abandon',
  'abandon',
  'abandon',
  'abandon',
  'abandon',
  'abandon',
  'abandon',
  'about',
] as const

export function buildBip39WordlistBody(
  leadingWords: readonly string[] = BIP39_SAMPLE_WORDS,
): string {
  const words = [...leadingWords]
  let index = words.length
  while (words.length < 2048) {
    words.push(`testword${index}`)
    index += 1
  }
  return words.join('\n')
}

export async function mockBip39Wordlist(
  page: Page,
  leadingWords: readonly string[] = BIP39_SAMPLE_WORDS,
) {
  const body = buildBip39WordlistBody(leadingWords)
  await page.route(BIP39_WORDLIST_ROUTE, async (route) => {
    await route.fulfill({
      status: 200,
      contentType: 'text/plain',
      body,
    })
  })
}

export async function fillSeedPhraseGrid(page: Page, words: readonly string[]) {
  if (words.length === 24) {
    await page.getByTestId('seed-word-count-24').click()
  }
  for (let index = 0; index < words.length; index += 1) {
    const word = words[index]
    if (typeof word !== 'string') {
      throw new Error(`seed word ${index + 1} was not available.`)
    }
    await page.getByTestId(`seed-word-${index + 1}`).fill(word)
  }
}

/** Simulate a synced passkey while preserving independent browser storage. */
export async function syncMockPasskey(
  sender: Page,
  receiver: Page,
): Promise<void> {
  await receiver.goto(new URL('/app/', sender.url()).href)
  const handle = await sender.evaluate(() => window.name)
  expect(handle.startsWith('nook-e2e-passkey:')).toBe(true)
  await receiver.evaluate((value) => {
    window.name = value
  }, handle)
  await receiver.reload()
}

export async function expectButtonFits(
  button: Locator,
  name: string,
  text = name,
) {
  await expect(button).toBeVisible()
  const bounds = await button.boundingBox()
  if (!bounds) throw new Error(`Missing button bounds for ${name}`)
  // The cut corner extends outside the border. Measure just the label and icon.
  await expect(button).toHaveAccessibleName(name)
  await expect(button).toHaveText(text, { useInnerText: true })
  const icons = button.locator('svg')
  await expect(icons.first()).toBeVisible()
  await expect(icons.last()).toBeVisible()
  const content = await button.evaluate((node) => {
    const range = document.createRange()
    range.selectNodeContents(node)
    const { left, top, right, bottom } = range.getBoundingClientRect()
    return { left, top, right, bottom }
  })
  expect(content.left).toBeGreaterThanOrEqual(bounds.x)
  expect(content.top).toBeGreaterThanOrEqual(bounds.y)
  expect(content.right).toBeLessThanOrEqual(bounds.x + bounds.width)
  expect(content.bottom).toBeLessThanOrEqual(bounds.y + bounds.height)
}

/** After Standard recovery, the unlocked keyring opens the additional-vault
 * dialog directly, outside first-run setup. */
export async function createStandardVaultFromKeyring(
  page: Page,
  vaultName = 'Test vault',
): Promise<void> {
  const card = await establishVaultlessKeyring(page)
  await card.getByTestId('keyring-new-vault').click()
  await page.getByTestId('login-vault-name-input').fill(vaultName)
  await page.getByTestId('login-create-additional-vault-btn').click()
  await expectFirstVaultOpen(page, vaultName)
  await waitForStorageChainIdle(page)
}

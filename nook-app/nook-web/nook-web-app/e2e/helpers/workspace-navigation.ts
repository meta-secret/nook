import { expect, type Locator, type Page } from '@playwright/test'
import { ENROLLMENT_UNLOCK_TIMEOUT_MS, UI_TIMEOUT_MS } from './environment'

/** Press a control that is visible and enabled right now. A panel can
 * re-render between that check and the press; the caller's next poll then
 * sees the new state. */
export async function pressIfReady(control: Locator): Promise<boolean> {
  const ready = control.and(control.page().locator(':enabled'))
  if (!(await ready.isVisible())) return false
  try {
    await ready.click({ timeout: 1_000 })
    return true
  } catch {
    return false
  }
}

/** Management pages of the unified identity and vault workspace. */
export enum ManagePage {
  Keys = 'keys',
  Vaults = 'vaults',
  Settings = 'settings',
  Devices = 'devices',
  Sync = 'sync',
  Import = 'import',
}

/** How each identity page opens from the identity panel beside its card.
 * The vault's own pages open from its panel. */
const MANAGE_PAGE_OPENERS: Record<
  Exclude<ManagePage, ManagePage.Import>,
  string
> = {
  [ManagePage.Sync]: 'overview-open-sync',
  [ManagePage.Devices]: 'overview-open-devices',
  [ManagePage.Vaults]: 'overview-open-vaults',
  [ManagePage.Keys]: 'overview-keys',
  [ManagePage.Settings]: 'overview-browser-settings',
}

const MANAGE_PAGE_MARKERS: Record<ManagePage, string> = {
  [ManagePage.Keys]: 'identity-keys',
  [ManagePage.Vaults]: 'vault-admin-vaults-section',
  [ManagePage.Settings]: 'browser-settings-panel',
  [ManagePage.Devices]: 'vault-devices-panel',
  [ManagePage.Sync]: 'storage-providers-section',
  [ManagePage.Import]: 'vault-import-export-section',
}

/** Sections of the vault page, named by their tab test ids. */
export enum VaultSection {
  Secrets = 'secrets',
  PersonalData = 'personal-data',
}

/** Switch the open vault page to a section; cards and personal data live apart from secrets. */
export async function openVaultSection(
  page: Page,
  section: VaultSection,
): Promise<void> {
  const tab = page.getByTestId(`vault-section-${section}`)
  await tab.click({ timeout: UI_TIMEOUT_MS })
  await expect(tab).toHaveAttribute('aria-selected', 'true', {
    timeout: UI_TIMEOUT_MS,
  })
}

/** The storage choice starts vault creation. Only the later setup action opens a vault. */
export const SETUP_OPEN_EXISTING_VAULT =
  '[data-testid="setup-open-vault"]:not([data-testid="first-run-storage-step"] *)'

/** Open the current vault from its card or the single-vault setup guide. */
export function openVaultButton(page: Page): Locator {
  return page
    .getByTestId('vault-panel-open')
    .or(page.locator(SETUP_OPEN_EXISTING_VAULT))
    .and(page.locator(':enabled'))
    .filter({ visible: true })
    .first()
}

export type WorkspaceControls = {
  readonly page: Page
  readonly selectors: readonly string[]
}

/** Wait in the browser for the first actionable surface in priority order.
 * The eventual click still uses Playwright's visibility, stability and input checks. */
export async function visibleWorkspaceControl({
  page,
  selectors,
}: WorkspaceControls) {
  const handle = await page.waitForFunction(
    (ordered) =>
      ordered.find((selector) =>
        [...document.querySelectorAll<HTMLElement>(selector)].some(
          (element) =>
            element.getClientRects().length > 0 &&
            getComputedStyle(element).visibility === 'visible' &&
            !element.matches(':disabled, [aria-disabled="true"]'),
        ),
      ) || false,
    selectors,
    { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS },
  )
  const selector = await handle.jsonValue()
  await handle.dispose()
  if (!selector) throw new Error('No visible workspace control')
  return selector
}

/** Return to the open vault's secret list from any workspace page. */
export async function openVaultPage(page: Page): Promise<void> {
  const panel = '[data-testid="vault-panel"]'
  const enter = `[data-testid="vault-panel-open"]:enabled, ${SETUP_OPEN_EXISTING_VAULT}:enabled`
  const openRow =
    '[data-testid="identity-vault-row"][data-state="open"]:not([aria-expanded="true"])'
  const identities =
    'body:has([data-testid="setup-back-to-cloud"]) [data-testid="header-identities-btn"]'
  const flowBack =
    '[data-testid="add-device-back"], [data-testid="identity-page-back"]'
  const pageBack =
    'body:not(:has([data-testid="vault-page-bar"], [data-testid="identities-hub"])) [data-testid="page-bar-back"]'
  const selectors = [
    panel,
    '[data-testid="dashboard-vault-import"] [data-testid="import-category-back"]',
    '[data-testid="dashboard-import-back"]',
    enter,
    openRow,
    identities,
    flowBack,
    pageBack,
  ]
  const deadline = Date.now() + ENROLLMENT_UNLOCK_TIMEOUT_MS
  while (Date.now() < deadline) {
    const request: WorkspaceControls = { page, selectors }
    const control = await visibleWorkspaceControl(request)
    if (control === panel) return
    await page
      .locator(control)
      .filter({ visible: true })
      .first()
      .click({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
    if (control === enter) break
    if (control === openRow) {
      // Expanding the currently open store exposes its own Open action.
      await expect(
        page
          .locator(enter)
          .or(page.locator(panel))
          .filter({ visible: true })
          .first(),
      ).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
    }
  }
  await expect(page.getByTestId('vault-panel')).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
}

/** Wait for the keyring workspace to appear. */
export async function showIdentityCards(page: Page): Promise<void> {
  await expect(page.getByTestId('identities-hub')).toBeVisible({
    timeout: UI_TIMEOUT_MS,
  })
}

/** Open the identities page using its workspace navigation. */
export async function openIdentitiesPage(page: Page): Promise<void> {
  if (await page.getByTestId('identities-hub').isVisible()) return
  await page
    .getByTestId('header-identities-btn')
    .click({ timeout: UI_TIMEOUT_MS })
  await showIdentityCards(page)
}

/** Open the open vault's panel beside its card on the identities page: its
 * imports and browser extension live there. */
export async function openOpenVaultPanel(page: Page): Promise<void> {
  if (!(await page.getByTestId('identities-hub').isVisible())) {
    await openIdentitiesPage(page)
  }
  const categoryBack = page
    .getByTestId('dashboard-vault-import')
    .getByTestId('import-category-back')
  if (await categoryBack.isVisible()) await categoryBack.click()
  const importBack = page.getByTestId('dashboard-import-back')
  if (await importBack.isVisible()) await importBack.click()
  const openRow = page
    .locator('[data-testid="identity-vault-row"][data-state="open"]')
    .first()
  await expect(openRow).toBeVisible({ timeout: UI_TIMEOUT_MS })
  if ((await openRow.getAttribute('aria-expanded')) !== 'true') {
    await openRow.click()
  }
  await expect(page.getByTestId('vault-panel-manage')).toBeVisible({
    timeout: UI_TIMEOUT_MS,
  })
}

/** Open one management page from wherever the workspace currently is. */
export async function openManagePage(
  page: Page,
  target: ManagePage,
): Promise<void> {
  const marker = page.getByTestId(MANAGE_PAGE_MARKERS[target])
  if (await marker.isVisible()) return
  // Imports belong to the open vault: its row opens its panel.
  if (target === ManagePage.Import) {
    await openOpenVaultPanel(page)
    await page.getByTestId('vault-panel-import').click()
    await expect(marker).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
    return
  }
  // Every identity page opens from the identity panel beside the card.
  await openIdentityPanel(page)
  // Without a sync provider the panel offers adding one, which opens Sync.
  const navItem =
    target === ManagePage.Sync
      ? page
          .getByTestId('overview-open-sync')
          .or(page.getByTestId('identity-action-add-sync'))
          .first()
      : page.getByTestId(MANAGE_PAGE_OPENERS[target]).first()
  await expect(navItem).toBeVisible({ timeout: UI_TIMEOUT_MS })
  await navItem.click()
  // Identity pages read the identity directory, which retries while the
  // vault engine is busy with a sync.
  await expect(marker).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
}

/**
 * Open the identity Keys page from the authenticated workspace or, while
 * locked, through Manage on the current identity card (which unlocks it).
 */
export async function openKeysPage(page: Page): Promise<void> {
  // Manage on a locked card opens the same menu; its items unlock first.
  await openManagePage(page, ManagePage.Keys)
}

/** Open the identity panel beside the current identity's card. */
export async function openIdentityPanel(page: Page): Promise<void> {
  if (!(await page.getByTestId('identities-hub').isVisible())) {
    await openIdentitiesPage(page)
  }
  const toggle = page
    .getByTestId('identity-card')
    .getByTestId('identity-overview-toggle')
  // The hub shell appears before its keyring and cloud mounts finish loading.
  await expect(toggle).toBeEnabled({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  if ((await toggle.getAttribute('aria-expanded')) !== 'true') {
    await toggle.click()
  }
  await expect(page.getByTestId('identity-overview')).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
}

/** Open cloud setup from the keyring's protection checklist: the vault page
 * offers no sync setup of its own. */
export async function openCloudSetupFromKeyring(page: Page): Promise<void> {
  await openIdentitiesPage(page)
  const toggle = page.getByTestId('identity-protection-toggle')
  await expect(toggle).toBeEnabled({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  if ((await toggle.getAttribute('aria-expanded')) === 'false') {
    await toggle.click()
  }
  await page
    .getByTestId('identity-protection')
    .getByTestId('identity-protection-action')
    .click()
  await expect(page).toHaveURL(/\/setup\?step=cloud&from=keyring$/)
}

/** Add any provider, including a local folder, through explicit management. */
export async function beginAddSyncProvider(page: Page): Promise<void> {
  const picker = page.getByTestId('provider-picker-list')
  if (await picker.isVisible()) return
  const add = page.getByTestId('add-provider-btn').first()
  if (!(await add.isVisible())) await openManagePage(page, ManagePage.Sync)
  if (!(await picker.isVisible())) await add.click()
  await expect(picker).toBeVisible({ timeout: UI_TIMEOUT_MS })
}

/** Open the add-device flow from the identity panel. Without a cloud sync
 * provider the panel locks the action, so the flow, whose first step then
 * asks for a provider, opens directly as its route would. */
export async function openAddDevice(page: Page): Promise<void> {
  await openIdentityPanel(page)
  const item = page.getByTestId('identity-action-add-device').first()
  await expect(item).toBeVisible({ timeout: UI_TIMEOUT_MS })
  if (await item.isEnabled()) {
    await item.click()
  } else {
    await page.evaluate(() => {
      history.pushState({}, '', '/identity/devices/add')
      window.dispatchEvent(new PopStateEvent('popstate'))
    })
  }
  await expect(page.getByTestId('add-device-page')).toBeVisible({
    timeout: UI_TIMEOUT_MS,
  })
}

/** Switch to another vault from its row on the identities page: its panel
 * unlocks it with the identity's key, then opens it. */
export async function switchToVaultFromIdentities(
  page: Page,
  storeId: string,
): Promise<void> {
  const row = page.locator(
    `[data-testid="identity-vault-row"][data-store-id="${storeId}"]`,
  )
  await expect(row).toBeVisible({ timeout: UI_TIMEOUT_MS })
  if ((await row.getAttribute('aria-expanded')) !== 'true') await row.click()
  const vaultPanel = page.getByTestId('vault-panel')
  const unlock = page.getByTestId('vault-panel-unlock')
  const open = page.getByTestId('vault-panel-open')
  await expect
    .poll(
      async () => {
        if (await vaultPanel.isVisible()) return 'open'
        if (!(await pressIfReady(unlock))) await pressIfReady(open)
        return 'waiting'
      },
      { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS },
    )
    .toBe('open')
}

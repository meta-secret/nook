import { expect, test, type Locator, type Page } from '@playwright/test'
import path from 'node:path'
import { MOCK_AUTH_DEFAULT_PIN } from '../e2e/mock-auth/accounts'
import { approveExtensionConnect } from '../e2e/helpers/extension-approval'
import { ensurePinProtectedPopup } from '../e2e/helpers/pin-device'
import {
  readExtensionStorage,
  reuseNookTabForConnect,
} from '../e2e/helpers/extension-smoke-runtime'
import {
  openIdentitiesPage,
  openIdentityPanel,
  openVaultAfterIdentityJoin,
  passExtensionStep,
  startFirstRun,
  showIssuedEnrollmentLink,
} from '../../nook-web-app/e2e/helpers'
import {
  flushNookLogPersistQueue,
  readPersistedAppLogs,
} from '../../nook-web-app/e2e/helpers/app-logs'
import {
  firstPage,
  launchDevBrowser,
  reportLogs,
  type DevBrowser,
} from './dev-browser'

const PAIRING_GRANT_PREFIX = 'nook:extension-pairing-grant:'

/** One device's window and how much of its logs the audit has read. */
type OpenedDevice = {
  readonly name: string
  readonly browser: DevBrowser
  consoleRead: number
  appLogReadUntil: string
}

/** Console lines that report a problem: errors, warnings, and uncaught
 * page errors. */
const CONSOLE_PROBLEM = /^\[(error|warning|pageerror)\]/
const CONSOLE_ERROR = /^\[(error|pageerror)\]/

/** One console line or app log entry the audit reports. */
type LogProblem = { readonly error: boolean; readonly text: string }

/**
 * The devices of one scenario: each is a Brave window on its own profile,
 * a folder named after the device under the task's scenario folder, so the
 * task reopens every device a scenario opened. After each step, every
 * device's new console lines and app log entries are audited; an error on
 * any device fails the scenario once its steps are done.
 */
export class ScenarioDevices {
  private readonly opened: OpenedDevice[] = []
  private readonly errors: string[] = []

  constructor(private readonly root: string) {}

  /** Open the named device's Brave window. */
  async open(name: string): Promise<DevBrowser> {
    const browser = await launchDevBrowser(path.join(this.root, name))
    this.opened.push({ name, browser, consoleRead: 0, appLogReadUntil: '' })
    return browser
  }

  get browsers(): readonly DevBrowser[] {
    return this.opened.map((device) => device.browser)
  }

  /** Every error the audit found, by step and device. */
  get auditErrors(): readonly string[] {
    return this.errors
  }

  /** Run one step, then audit what every device logged during it. */
  async step(title: string, run: () => Promise<void>): Promise<void> {
    await run()
    const problems: LogProblem[] = []
    for (const device of this.opened) {
      problems.push(...(await this.newProblems(device)))
    }
    const errors = problems.filter((problem) => problem.error)
    this.errors.push(...errors.map((problem) => `${title}: ${problem.text}`))
    const listed = problems.map((problem) => problem.text).join('\n  ')
    console.log(
      problems.length === 0
        ? `✓ ${title}: no errors or warnings`
        : `${errors.length === 0 ? '!' : '✗'} ${title}\n  ${listed}`,
    )
  }

  /** A device's console problems and app log warnings and errors since the
   * last audit. */
  private async newProblems(device: OpenedDevice): Promise<LogProblem[]> {
    const problems: LogProblem[] = []
    const lines = device.browser.consoleLines.slice(device.consoleRead)
    device.consoleRead = device.browser.consoleLines.length
    for (const line of lines) {
      if (!CONSOLE_PROBLEM.test(line)) continue
      problems.push({
        error: CONSOLE_ERROR.test(line),
        text: `${device.name} console ${line}`,
      })
    }
    const page = device.browser.context
      .pages()
      .find((candidate) => candidate.url().startsWith('https://localhost:5173'))
    if (!page) return problems
    await flushNookLogPersistQueue(page)
    const entries = await readPersistedAppLogs(page)
    const fresh = entries.filter((entry) => entry.ts > device.appLogReadUntil)
    for (const entry of fresh) {
      if (entry.ts > device.appLogReadUntil) device.appLogReadUntil = entry.ts
      if (entry.level !== 'warn' && entry.level !== 'error') continue
      problems.push({
        error: entry.level === 'error',
        text: `${device.name} app-log ${entry.level} [${entry.scope}] ${entry.message} ${entry.data ? entry.data : ''}`,
      })
    }
    return problems
  }
}

/** One scenario's steps, run on the devices it opens. */
type ScenarioSteps = (devices: ScenarioDevices) => Promise<void>

/** Run a scenario's steps. A failure writes each device's console and app
 * logs before it stops the scenario; every window closes, so the task can
 * reopen their profiles for a person. */
export async function runScenario(steps: ScenarioSteps): Promise<void> {
  const testInfo = test.info()
  const root = process.env.NOOK_SCENARIO_ROOT
  if (!root) {
    throw new Error(
      'NOOK_SCENARIO_ROOT names the folder of the scenario profiles.',
    )
  }
  const devices = new ScenarioDevices(root)
  try {
    await steps(devices)
    if (devices.auditErrors.length > 0) {
      throw new Error(
        `The scenario logged errors:\n${devices.auditErrors.join('\n')}`,
      )
    }
  } catch (failure) {
    for (const [index, browser] of devices.browsers.entries()) {
      await reportLogs(browser, (name) =>
        testInfo.outputPath(`device-${index + 1}-${name}`),
      )
    }
    throw failure
  } finally {
    for (const browser of devices.browsers) await browser.context.close()
  }
}

/** Protect this browser's key with the scenario PIN, at a device
 * protection prompt that is already showing. With passkeys unavailable the
 * prompt reaches its PIN form through its own steps: the existing-passkey
 * attempt finds none, the new-key choice, then setup. */
export async function protectWithPin(page: Page): Promise<void> {
  const pinInput = page.getByTestId('device-protection-pin-input')
  const createChoice = page.getByTestId('device-protection-create-new-choice')
  const setup = page.getByTestId('device-protection-setup-btn')
  await expect(pinInput.or(createChoice).or(setup).first()).toBeVisible()
  if (!(await pinInput.isVisible()) && !(await setup.isVisible())) {
    await createChoice.click()
    await expect(pinInput.or(setup).first()).toBeVisible()
  }
  if (!(await pinInput.isVisible())) await setup.click()
  await pinInput.fill(MOCK_AUTH_DEFAULT_PIN)
  await page
    .getByTestId('device-protection-pin-confirm')
    .fill(MOCK_AUTH_DEFAULT_PIN)
  await page.getByTestId('device-protection-pin-setup-btn').click()
}

/** The extension's own key: a PIN, as without passkeys. */
export async function protectExtensionWithPin(
  browser: DevBrowser,
): Promise<void> {
  const setup = await browser.context.newPage()
  await setup.goto(browser.popupUrl)
  await ensurePinProtectedPopup(setup, MOCK_AUTH_DEFAULT_PIN)
  await setup.close()
}

/** Open the web vault in the first tab and start first run with a PIN key,
 * past the extension step, up to the choice between cloud and local storage. */
export async function startVaultWithPin(browser: DevBrowser): Promise<Page> {
  const vault = await firstPage(browser)
  await vault.goto('/app/')
  await startFirstRun(vault)
  await expect(vault.getByTestId('first-run-protect-step')).toBeVisible()
  await protectWithPin(vault)
  await passExtensionStep(vault)
  return vault
}

/** Save one login in the open vault, for the extension to offer. */
export async function saveLogin(page: Page): Promise<void> {
  await page.getByTestId('add-secret-btn').click()
  await page.getByTestId('item-type-login').click()
  await page.getByTestId('secret-label').fill('https://example.com')
  await page.getByTestId('login-username').fill('scenario-user')
  await page.getByTestId('secret-value').fill('scenario-password-not-real')
  await page.getByTestId('save-secret-btn').click()
  await expect(
    page.getByTestId('vault-group-login').getByTestId('secret-row').last(),
  ).toBeVisible()
}

/** The connect route asks to unlock the keyring before its consent; a
 * PIN-protected keyring takes its PIN in the card's PIN field. */
async function showConsentWithPin(page: Page): Promise<void> {
  const consent = page.getByTestId('extension-connect-consent')
  const unlock = page.getByTestId('extension-request-unlock')
  const pinInput = page.getByTestId('card-pin-input')
  await expect(consent.or(unlock).or(pinInput).first()).toBeVisible()
  if (await unlock.isVisible()) await unlock.click()
  if (!(await consent.isVisible())) {
    await expect(consent.or(pinInput).first()).toBeVisible()
  }
  if (await pinInput.isVisible()) {
    await pinInput.fill(MOCK_AUTH_DEFAULT_PIN)
    await page.getByTestId('card-pin-submit').click()
  }
  await expect(consent).toBeVisible()
}

/** Pair the extension: the popup's connect request opens in the vault tab,
 * whose keyring approves the extension, which then holds its grant. */
export async function pairExtension(
  browser: DevBrowser,
  vault: Page,
): Promise<void> {
  const pair = await browser.context.newPage()
  await pair.goto(`${browser.popupUrl}?intent=pair`)
  const connectButton = pair.getByTestId('connect-simple-vault-btn')
  await expect(connectButton).toBeVisible()
  const connectPage = await reuseNookTabForConnect({
    context: browser.context,
    nookPage: vault,
    connect: () => connectButton.click(),
  })
  await showConsentWithPin(connectPage)
  await approveExtensionConnect(connectPage)
  await expect
    .poll(async () =>
      Object.keys(await readExtensionStorage(browser.context)).some((key) =>
        key.startsWith(PAIRING_GRANT_PREFIX),
      ),
    )
    .toBe(true)
  await pair.close()
}

/** The one-time passphrase scenario invites carry; the joining device types
 * it, as a person would read it off the inviting screen. */
const SCENARIO_INVITE_PASSPHRASE = 'scenario invite passphrase'

/** Issue a one-time invite from the keyring open in `page`, with this
 * device's key for each provider, and return its link. */
export async function issueInvite(page: Page): Promise<string> {
  // As a person does it: the app keeps syncing on its own timers, which the
  // e2e invite helpers pause.
  await expect(page.getByTestId('onboard-device-panel')).toBeVisible()
  await page.getByTestId('onboard-customize-passphrase').click()
  await page
    .getByTestId('onboard-passphrase-input')
    .fill(SCENARIO_INVITE_PASSPHRASE)
  await page.getByTestId('onboard-device-submit').click()
  const link = await (await showIssuedEnrollmentLink(page)).inputValue()
  expect(link.includes('#enroll=')).toBe(true)
  return link.trim()
}

/** Join the keyring from its invite on a browser that has no key yet: the
 * passphrase, then a PIN for this browser's own key, then the invited
 * vault opened with the login it holds. */
export async function joinWithInvite(page: Page, link: string): Promise<void> {
  await page.goto(link)
  await expect(page.getByTestId('join-this-device')).toBeVisible()
  await page.getByTestId('receiver-protect-device').click()
  await protectWithPin(page)
  await page
    .getByTestId('enrollment-password-input')
    .fill(SCENARIO_INVITE_PASSPHRASE)
  await page.getByTestId('submit-enrollment-code-btn').click()
  const cloud = page.getByTestId('receiver-connect-cloud')
  const prompt = page.getByTestId('device-protection-gate')
  await expect(cloud.or(prompt).filter({ visible: true }).first()).toBeVisible()
  if (await prompt.isVisible()) await protectWithPin(page)
  await cloud.getByTestId('submit-enrollment-code-btn').click()
  const save = page.getByTestId('receiver-save-offline')
  await expect(save.or(prompt).filter({ visible: true }).first()).toBeVisible()
  if (await prompt.isVisible()) await protectWithPin(page)
  await openVaultAfterIdentityJoin(page)
  await expect(
    page.getByTestId('vault-group-login').getByTestId('secret-row').first(),
  ).toBeVisible()
}

/** Reload the vault and unlock its keyring with the scenario PIN, as a
 * person does after reopening the browser, and open its vault. Scenarios
 * never pause the app's sync timers, as e2e helpers do. */
export async function reloadAndUnlockWithPin(page: Page): Promise<void> {
  await reopenAndUnlockKeyring(page)
  // The unlocked keyring keeps its vault selected but closed: its row opens
  // the vault panel, whose Open enters the vault.
  await page.getByTestId('identity-vault-row').first().click()
  // A vault not on this browser opens from the provider as its row is
  // picked; the panel's Open vault then goes into it.
  await page.getByTestId('vault-panel-open').click()
  await expect(page.getByTestId('vault-panel')).toBeVisible()
}

/** Reopen the app and unlock the keyring with the scenario PIN, leaving
 * its vault closed: what a person sees right after reopening the browser. */
export async function reopenAndUnlockKeyring(page: Page): Promise<void> {
  await page.goto('/app/')
  const pin = page.getByTestId('card-pin-input')
  const unlock = page.getByTestId('identity-unlock').first()
  await expect(pin.or(unlock).first()).toBeVisible()
  if (!(await pin.isVisible())) await unlock.click()
  await pin.fill(MOCK_AUTH_DEFAULT_PIN)
  await page.getByTestId('card-pin-submit').click()
  await expect(pin).toHaveCount(0)
}

/** Right after the keyring unlocks, with no vault open, its card on the
 * keyrings page already counts both devices: no protection checklist. */
export async function expectUnlockedKeyringCountsBothDevices(
  page: Page,
  keyringName: string,
): Promise<void> {
  const card = page.getByRole('article', { name: keyringName })
  await expect(card).toHaveAttribute('data-status', 'unlocked')
  await expect(card.getByTestId('identity-protection-toggle')).toHaveCount(0, {
    timeout: 15_000,
  })
}

/** One step of a keyring's set-up journey as the panel shows it. */
type JourneyStep = readonly [task: string, state: string]

/** What the keyring's set-up journey shows on this device. */
export type ExpectedJourney = {
  readonly keyringName: string
  /** The card row's progress, as "2 of 3 done". */
  readonly progress: string
  readonly steps: readonly JourneyStep[]
  /** The one leading action's label. */
  readonly lead: string
}

/** Open the guide unless it already expanded after unlock. */
async function openJourney(
  page: Page,
  expected: Pick<ExpectedJourney, 'keyringName' | 'progress'>,
): Promise<Locator> {
  await openIdentitiesPage(page)
  const card = page.getByRole('article', { name: expected.keyringName })
  const toggle = card.getByTestId('identity-protection-toggle')
  await expect(toggle).toContainText(expected.progress, { timeout: 90_000 })
  // An explicitly selected vault takes precedence over automatic setup.
  if ((await toggle.getAttribute('aria-expanded')) === 'false') {
    await toggle.click()
  }
  await expect(toggle).toHaveAttribute('aria-expanded', 'true')
  return toggle
}

/** Enter the device invite from an existing keyring's setup guide. */
export async function prepareDeviceInvite(
  page: Page,
  progress: string,
): Promise<void> {
  await openJourney(page, { keyringName: 'Personal', progress })
  const addDevice = page.getByTestId('identity-protection-action')
  await expect(addDevice).toHaveText('Add a second device')
  await addDevice.click()
  await expect(page.getByTestId('onboard-device-submit')).toBeEnabled()
}

/** Check the setup steps and leading action, then leave the panel closed. */
export async function expectJourney(
  page: Page,
  expected: ExpectedJourney,
): Promise<void> {
  const toggle = await openJourney(page, expected)
  const steps = page.getByTestId('identity-protection-step')
  await expect(steps).toHaveCount(expected.steps.length)
  for (const [index, [task, state]] of expected.steps.entries()) {
    await expect(steps.nth(index)).toHaveAttribute('data-task', task)
    await expect(steps.nth(index)).toHaveAttribute('data-state', state)
  }
  await expect(page.getByTestId('identity-protection-action')).toHaveText(
    expected.lead,
  )
  await page.getByTestId('identity-protection-close').click()
  await expect(toggle).toHaveAttribute('aria-expanded', 'false')
}

/** The keyring on this device knows both devices without being asked to
 * sync: the keyrings page shows it by name with its set-up journey complete
 * (both protections and this browser's extension), so the row is gone. */
export async function expectBothDevicesCounted(
  page: Page,
  keyringName: string,
): Promise<void> {
  await openIdentitiesPage(page)
  const card = page.getByRole('article', { name: keyringName })
  await expect(card).toBeVisible()
  await expect(card.getByTestId('identity-protection-toggle')).toHaveCount(0, {
    timeout: 90_000,
  })
}

/** The keyring panel lists one row per device: this device's web vault and
 * extension as two keys in one row, the joined device in its own. */
export async function expectDevicesGrouped(page: Page): Promise<void> {
  await openIdentityPanel(page)
  const rows = page.getByTestId('identity-panel-device')
  await expect(rows).toHaveCount(2)
  const here = rows.filter({ hasText: 'This device' })
  await expect(here.getByTestId('identity-panel-device-key-count')).toHaveText(
    '2 keys',
  )
  await expect(
    here.getByTestId('identity-panel-device-apps').locator('li'),
  ).toHaveCount(2)
}

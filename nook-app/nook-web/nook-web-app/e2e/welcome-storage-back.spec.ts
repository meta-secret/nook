import { protectPassphraseArtifacts } from './helpers/passphrase-artifacts'
import { expect, test } from './fixtures'
import { en as enLocale } from '../tests/fixtures/locales'
import {
  ENROLLMENT_UNLOCK_TIMEOUT_MS,
  openReturningVaultRoutes,
  waitForVaultAppMount,
} from './helpers'
import { readDevicePassphrase } from './helpers/device-passphrase'
import { checkSetupBack } from './helpers/setup-back'
import { checkWelcomeActionBar } from './helpers/setup-diagram'

// Generated words must stay out of browser artifacts.
protectPassphraseArtifacts(test)
for (const route of ['local', 'sync', 'create', 'passphrase'] as const) {
  test(`restores all welcome actions after existing passkey Back before ${route}`, async ({
    page,
  }, testInfo) => {
    test.skip(testInfo.project.name !== 'simple-isolation', 'Simple onboarding')
    await page.setViewportSize({ width: 440, height: 956 })
    await page.goto('/')
    await waitForVaultAppMount(page)
    await page.evaluate(() => {
      const credentials = navigator.credentials
      for (const method of ['get', 'create'] as const) {
        const original = credentials[method].bind(credentials)
        Object.defineProperty(credentials, method, {
          value(options: CredentialRequestOptions & CredentialCreationOptions) {
            performance.mark('prompt-' + method)
            return original(options)
          },
        })
      }
    })
    const prompts = () =>
      page.evaluate(() =>
        performance
          .getEntriesByType('mark')
          .map((mark) => mark.name)
          .filter((name) => name.startsWith('prompt-')),
      )
    const storage = page.getByTestId('first-run-storage-step')
    const useExisting = async () => {
      await openReturningVaultRoutes(page)
      await page.getByTestId('device-protection-use-existing-choice').click()
      await expect(storage).toBeVisible({
        timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
      })
    }
    await useExisting()
    const back = page.getByTestId('setup-local-back')
    await checkSetupBack(
      back,
      storage.getByRole('heading', {
        name: enLocale.first_run.storage_title,
      }),
    )
    await back.click()
    const welcome = page.getByTestId('first-vault-start')
    const create = welcome.getByTestId('device-protection-setup-btn')
    await expect(create).toBeFocused()
    await expect(create.locator('svg[class*="fingerprint"]')).toBeVisible()
    await checkWelcomeActionBar(welcome, enLocale)
    const passphrase = welcome.getByTestId(
      'device-protection-device-passphrase-choice',
    )
    await passphrase.click()
    if (route === 'passphrase') {
      const generated = await readDevicePassphrase(
        page.getByTestId('device-protection-device-passphrase-words'),
      )
      await page
        .getByTestId('device-protection-device-passphrase-continue')
        .click()
      await generated.confirm(
        page.getByTestId('device-protection-device-passphrase-input'),
      )
      await page
        .getByTestId('device-protection-device-passphrase-confirm')
        .click()
      await storage
        .getByTestId('setup-open-vault')
        .click({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
      await expect(page.getByTestId('vault-panel')).toBeVisible({
        timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
      })
      expect(await prompts()).toEqual(['prompt-get'])
      return
    }
    await page.getByTestId('device-protection-device-passphrase-cancel').click()
    await expect(passphrase).toBeFocused()
    expect(await prompts()).toEqual(['prompt-get'])
    if (route === 'create') {
      await create.click()
      await expect(storage).toBeVisible({
        timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
      })
      expect(await prompts()).toContain('prompt-create')
      return
    }
    await useExisting()
    await storage
      .getByTestId(route === 'local' ? 'setup-open-vault' : 'setup-start-cloud')
      .click()
    await expect(
      page.getByTestId(
        route === 'local' ? 'vault-panel' : 'provider-option-s3',
      ),
    ).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    expect(await prompts()).toEqual(['prompt-get', 'prompt-get'])
  })
}

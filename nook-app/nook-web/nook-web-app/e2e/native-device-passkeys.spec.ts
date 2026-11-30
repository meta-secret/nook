import { expect, test, type Page } from '@playwright/test'
import { ENROLLMENT_UNLOCK_TIMEOUT_MS } from './helpers/environment'
import { readDeviceId } from './helpers/protected-device-identity'
import { startFirstRun } from './helpers/vault-setup'

// Use Playwright's isolated page directly so the normal passkey mock never
// replaces navigator.credentials. The authenticator exists only in this test.
test.beforeEach(({ browserName, baseURL }) => {
  test.skip(
    browserName !== 'chromium',
    'Virtual WebAuthn requires Chromium CDP',
  )
  test.skip(
    !baseURL ||
      !['localhost', '127.0.0.1', '[::1]'].includes(new URL(baseURL).hostname),
    'Both loopback hostnames must reach the same local test server',
  )
})

async function openProtection(page: Page, url: URL) {
  await page.goto(url.href)
  await startFirstRun(page)
  await expect(page.getByTestId('first-run-protect-step')).toBeVisible()
}

async function createAuthenticator(page: Page) {
  const session = await page.context().newCDPSession(page)
  await session.send('WebAuthn.enable')
  let registrations = 0
  session.on('WebAuthn.credentialAdded', () => {
    registrations += 1
  })
  await session.send('WebAuthn.addVirtualAuthenticator', {
    options: {
      protocol: 'ctap2',
      ctap2Version: 'ctap2_1',
      transport: 'internal',
      hasResidentKey: true,
      hasUserVerification: true,
      isUserVerified: true,
      hasPrf: true,
      automaticPresenceSimulation: true,
    },
  })
  return { session, registrations: () => registrations }
}

test('recovers the same device on localhost with its original discoverable passkey', async ({
  page,
  baseURL,
}) => {
  const url = new URL('/app/', baseURL)
  url.hostname = 'localhost'
  const authenticator = await createAuthenticator(page)
  await openProtection(page, url)
  await page.getByTestId('device-protection-use-existing-choice').click()
  await expect(page.getByRole('alert')).toHaveText("Your passkey wasn't used")
  expect(authenticator.registrations()).toBe(0)

  await page.getByTestId('device-protection-setup-btn').click()
  await expect(page.getByTestId('first-run-vault-step')).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  const originalDevice = await readDeviceId(page)
  expect(authenticator.registrations()).toBe(1)

  await page.goto('about:blank')
  // Model a fresh Nook installation with the original OS authenticator.
  await authenticator.session.send('Storage.clearDataForOrigin', {
    origin: url.origin,
    storageTypes: 'all',
  })
  await openProtection(page, url)
  await page.getByTestId('device-protection-use-existing-choice').click()
  await expect(page.getByTestId('first-run-vault-step')).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  expect((await readDeviceId(page)) === originalDevice).toBe(true)
  expect(authenticator.registrations()).toBe(1)
  await expect(page.getByRole('alert')).toHaveCount(0)
})

test('explains the numeric loopback restriction for native authentication and registration', async ({
  page,
  baseURL,
}) => {
  const url = new URL('/app/', baseURL)
  url.hostname = '127.0.0.1'
  const authenticator = await createAuthenticator(page)
  for (const action of [
    'device-protection-use-existing-choice',
    'device-protection-setup-btn',
  ]) {
    await openProtection(page, url)
    await expect(page.getByRole('alert')).toHaveCount(0)
    await page.getByTestId(action).click()
    await expect(page.getByRole('alert')).toHaveText(
      /blocked passkeys at this address.*localhost.*same port/i,
    )
    await expect(
      page.getByTestId('device-protection-pin-setup-btn'),
    ).toBeHidden()
    await expect(page.getByTestId('first-run-vault-step')).toHaveCount(0)
    expect(authenticator.registrations()).toBe(0)
  }
})

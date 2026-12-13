import { expect, test } from '@playwright/test'
import { runScenario, startVaultWithPasskey } from './steps'

// Choosing cloud storage must not create a vault before discovery.
test('first run at the sync provider step with a passkey', async () => {
  await runScenario(async (devices) => {
    const browser = await devices.open('this-device')
    const vault = await startVaultWithPasskey(browser)
    await expect(vault.getByTestId('first-run-vault-step')).toHaveCount(0)
    await vault.getByTestId('setup-start-cloud').click()
    await expect(
      vault
        .getByTestId('setup-guide')
        .getByTestId('provider-option-oauth-file'),
    ).toBeVisible()
  })
})

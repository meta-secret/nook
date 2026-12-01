import { expect, test } from '@playwright/test'
import { nameFirstVault } from '../../nook-web-app/e2e/helpers'
import { runScenario, startVaultWithPin } from './steps'

// The offline vault exists before the cloud picker opens.
test('first run at the sync provider step with a PIN key', async () => {
  await runScenario(async (devices) => {
    const browser = await devices.open('this-device')
    const vault = await startVaultWithPin(browser)
    await nameFirstVault(vault, 'Local vault')
    await vault.getByTestId('setup-start-cloud').click()
    await expect(
      vault
        .getByTestId('setup-guide')
        .getByTestId('provider-option-oauth-file'),
    ).toBeVisible()
  })
})

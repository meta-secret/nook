import { expect, test } from '@playwright/test'
import { LocalS3Identity } from '../scripts/local-s3'
import {
  connectS3InFirstRun,
  openVaultPage,
  uniqueS3KeyPrefix,
} from '../../nook-web-app/e2e/helpers'
import { firstPage } from './dev-browser'
import {
  issueInvite,
  joinWithInvite,
  prepareDeviceInvite,
  runScenario,
  saveLogin,
  startVaultWithPasskey,
} from './steps'

test('the third setup step opens the same vault on another device', async () => {
  await runScenario(async (devices) => {
    const first = await devices.open('first-device')
    const vault = await startVaultWithPasskey(first)
    await connectS3InFirstRun(
      vault,
      {
        keyPrefix: uniqueS3KeyPrefix('first-run-link'),
        identity: LocalS3Identity.DeviceA,
      },
      'Citadel',
    )
    await openVaultPage(vault)
    await saveLogin(vault)
    await prepareDeviceInvite(vault, '1 of 3 done')

    const link = await issueInvite(vault)
    // Issuing a link leaves the third step current until another device joins.
    await expect(
      vault
        .getByRole('list', { name: 'Setup progress' })
        .locator('[aria-current="step"]'),
    ).toContainText('Link ready')
    const second = await devices.open('second-device')
    const joiner = await firstPage(second)
    await joinWithInvite(joiner, link)
    await expect(joiner.getByTestId('vault-panel')).toBeVisible()
  })
})

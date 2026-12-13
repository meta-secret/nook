import { test } from '@playwright/test'
import { LocalS3Identity } from '../scripts/local-s3'
import {
  connectS3InFirstRun,
  openVaultPage,
  uniqueS3KeyPrefix,
} from '../../nook-web-app/e2e/helpers'
import {
  pairExtension,
  protectExtensionWithPasskey,
  runScenario,
  saveLogin,
  startVaultWithPasskey,
} from './steps'

// A web vault keyring on the local S3 server, protected by a passkey, with one
// vault and a login, and the extension (also passkey-protected) paired with it.
test('S3 keyring with a passkey, a login, and the extension paired', async () => {
  await runScenario(async (devices) => {
    const browser = await devices.open('this-device')
    await protectExtensionWithPasskey(browser)
    const vault = await startVaultWithPasskey(browser)
    await connectS3InFirstRun(
      vault,
      {
        keyPrefix: uniqueS3KeyPrefix('scenario'),
        identity: LocalS3Identity.DeviceA,
      },
      'S3 keyring',
    )
    await openVaultPage(vault)
    await saveLogin(vault)
    await pairExtension(browser, vault)
  })
})

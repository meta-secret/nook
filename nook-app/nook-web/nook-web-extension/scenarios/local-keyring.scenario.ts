import { test } from '@playwright/test'
import { createFirstLocalVault } from '../../nook-web-app/e2e/helpers'
import {
  pairExtension,
  protectExtensionWithPasskey,
  runScenario,
  saveLogin,
  startVaultWithPasskey,
} from './steps'

// A keyring kept on this browser only, with no sync provider yet: a passkey
// key, one vault with a login, and the extension paired. The start for
// checking how a sync provider is added (the dev build's S3 form fills in
// the local S3 server with one click).
test('local keyring with a passkey, a login, the extension paired, no provider', async () => {
  await runScenario(async (devices) => {
    const browser = await devices.open('this-device')
    await protectExtensionWithPasskey(browser)
    const vault = await startVaultWithPasskey(browser)
    await createFirstLocalVault(vault, 'Local keyring')
    await saveLogin(vault)
    await pairExtension(browser, vault)
  })
})

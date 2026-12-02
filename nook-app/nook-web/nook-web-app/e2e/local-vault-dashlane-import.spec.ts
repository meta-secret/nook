import { expect, test, type Page } from './fixtures'
import {
  clearBrowserVault,
  connectLocalVault,
  ENROLLMENT_UNLOCK_TIMEOUT_MS,
  mockBip39Wordlist,
  openPasswordManagerImport,
  storedZip,
  openVaultPage,
  openVaultSection,
  VaultSection,
} from './helpers'

async function importDashlane(page: Page) {
  const result = page.getByTestId('dashlane-import-result')
  const error = page.getByTestId('dashlane-import-error')
  await page.getByTestId('dashlane-import-submit').click()
  await expect(result.or(error)).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  await expect(error).toHaveCount(0)
  return result
}

test.describe('local vault Dashlane import', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/app/')
    await mockBip39Wordlist(page)
    await clearBrowserVault(page)
    await page.reload()
    await connectLocalVault(page)
  })

  test('imports Dashlane credentials and verification codes from CSV', async ({
    page,
  }) => {
    const exportCsv = [
      'username,username2,username3,title,password,note,url,category,otpSecret',
      [
        'dash-alice',
        '',
        '',
        'Imported Dashlane account',
        'dashlane-imported-password',
        'Imported from Dashlane',
        'https://dashlane-import.example/login',
        'Work',
        'JBSWY3DPEHPK3PXP',
      ].join(','),
    ].join('\n')

    await openPasswordManagerImport(page, 'dashlane')
    await page.getByTestId('dashlane-export-file').setInputFiles({
      name: 'credentials.csv',
      mimeType: 'text/csv',
      buffer: Buffer.from(exportCsv),
    })
    const result = await importDashlane(page)
    await expect(result).toContainText('Imported 2 records')

    await openVaultPage(page)
    await expect(page.getByTestId('vault-group-login')).toContainText(
      'dash-alice',
    )
    await expect(page.getByTestId('vault-group-authenticator')).toContainText(
      'dash-alice',
    )

    await openPasswordManagerImport(page, 'dashlane')
    await page.getByTestId('dashlane-export-file').setInputFiles({
      name: 'credentials.csv',
      mimeType: 'text/csv',
      buffer: Buffer.from(exportCsv),
    })
    const duplicate = await importDashlane(page)
    await expect(duplicate).toContainText('Imported 0 records')
    await expect(duplicate).toContainText('2 duplicates')
    await openVaultPage(page)
    for (const kind of ['login', 'authenticator']) {
      const rows = page
        .getByTestId('vault-group-' + kind)
        .getByTestId('secret-row')
      await expect(rows).toHaveCount(1)
      await expect(rows).toContainText('dash-alice')
    }
  })

  test('imports Dashlane notes and credit cards from ZIP', async ({ page }) => {
    const credentials = [
      'username,title,password,note,url,category,otpUrl',
      'bob,GitHub,pass,,https://github.com,,',
    ].join('\n')
    const notes = ['title,note', 'Private,"Keep offline"'].join('\n')
    const payments = [
      'type,account_name,account_holder,cc_number,code,expiration_month,expiration_year',
      'credit_card,Travel,Ada Lovelace,4111111111111111,123,12,2030',
      'bank,Checking,Ada,999,,,',
    ].join('\n')
    const exportZip = storedZip({
      'credentials.csv': credentials,
      'securenotes.csv': notes,
      'payments.csv': payments,
    })

    await openPasswordManagerImport(page, 'dashlane')
    await page.getByTestId('dashlane-export-file').setInputFiles({
      name: 'dashlane-export.zip',
      mimeType: 'application/zip',
      buffer: exportZip,
    })
    const result = await importDashlane(page)
    await expect(result).toContainText('Imported 3 records')
    await expect(result).toContainText('1 unsupported')

    await openVaultPage(page)
    await expect(page.getByTestId('vault-group-login')).toContainText('bob')
    await expect(page.getByTestId('vault-group-secure-note')).toContainText(
      'Private',
    )
    await openVaultSection(page, VaultSection.PersonalData)
    const creditCardGroup = page.getByTestId('vault-group-credit-card')
    await expect(creditCardGroup).toContainText('Travel')
    await expect(creditCardGroup).not.toContainText('4111111111111111')
    await expect(creditCardGroup).not.toContainText('123')
    await openVaultSection(page, VaultSection.Secrets)
  })
})

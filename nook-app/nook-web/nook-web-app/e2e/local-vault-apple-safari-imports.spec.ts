import { expect, test } from './fixtures'
import {
  connectLocalVault,
  mockBip39Wordlist,
  submitPasswordManagerImport,
  openPasswordManagerImport,
  storedZip,
  openVaultPage,
} from './helpers'

test.describe('local vault Apple / Safari imports', () => {
  test.beforeEach(async ({ page }) => {
    await mockBip39Wordlist(page)
    await connectLocalVault(page)
  })

  test('imports Safari / Apple Passwords logins and verification codes from CSV', async ({
    page,
  }) => {
    const exportCsv = [
      'Title,URL,Username,Password,Notes,OTPAuth',
      [
        '"Imported Apple account"',
        'https://apple-import.example/login',
        'apple-alice',
        'apple-imported-password',
        '"Imported from Apple Passwords"',
        '"otpauth://totp/Apple%20Import%3Aapple-alice?secret=JBSWY3DPEHPK3PXP&issuer=Apple%20Import"',
      ].join(','),
    ].join('\n')

    await openPasswordManagerImport(page, 'apple-passwords')
    await page.getByTestId('apple-passwords-csv-file').setInputFiles({
      name: 'Passwords.csv',
      mimeType: 'text/csv',
      buffer: Buffer.from(exportCsv),
    })
    const result = await submitPasswordManagerImport(page, 'apple-passwords')
    await expect(result).toContainText('Imported 2 items')

    await openVaultPage(page)
    await expect(page.getByTestId('vault-group-login')).toContainText(
      'apple-alice',
    )
    await expect(page.getByTestId('vault-group-authenticator')).toContainText(
      'apple-alice',
    )

    await openPasswordManagerImport(page, 'apple-passwords')
    await page.getByTestId('apple-passwords-csv-file').setInputFiles({
      name: 'Passwords.csv',
      mimeType: 'text/csv',
      buffer: Buffer.from(exportCsv),
    })
    const duplicate = await submitPasswordManagerImport(page, 'apple-passwords')
    await expect(duplicate).toContainText('Imported 0 items')
    await expect(duplicate).toContainText('2 duplicates')
  })

  test('imports Safari browsing-data ZIP passwords', async ({ page }) => {
    const exportCsv = [
      'Title,URL,Username,Password,Notes,OTPAuth',
      [
        '"Imported Safari account"',
        'https://safari-import.example/login',
        'safari-alice',
        'safari-imported-password',
        '"Imported from Safari"',
        '',
      ].join(','),
    ].join('\n')
    const exportZip = storedZip({
      'Bookmarks.html': '<html></html>',
      'Passwords.csv': exportCsv,
      'PaymentCards.json': '{"payment_cards":[]}',
    })

    await openPasswordManagerImport(page, 'apple-passwords')
    await page.getByTestId('apple-passwords-csv-file').setInputFiles({
      name: 'Safari Export.zip',
      mimeType: 'application/zip',
      buffer: exportZip,
    })
    const result = await submitPasswordManagerImport(page, 'apple-passwords')
    await expect(result).toContainText('Imported 1 items')

    await openVaultPage(page)
    await expect(page.getByTestId('vault-group-login')).toContainText(
      'safari-alice',
    )
  })
})

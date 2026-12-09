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

  test('keeps the CSV import under the pointer when the success notice disappears', async ({
    page,
  }) => {
    await openPasswordManagerImport(page, 'apple-passwords')
    await page.getByTestId('apple-passwords-csv-file').setInputFiles({
      name: 'Passwords.csv',
      mimeType: 'text/csv',
      buffer: Buffer.from(
        'Title,URL,Username,Password,Notes,OTPAuth\nExample,https://example.test,alice,example,,',
      ),
    })
    const submit = page.getByTestId('apple-passwords-import-submit')
    await expect(submit).toBeEnabled()
    await page.evaluate(() => {
      window.__nookVault?.showSuccess('Vault loaded.')
    })
    const notice = page.getByTestId('app-success')
    await expect(notice).toBeVisible()
    await page.evaluate(() =>
      window.scrollTo(0, document.documentElement.scrollHeight),
    )
    await submit.hover()
    await page.mouse.down()
    // Dismiss exactly between press and release, as the success timer can.
    await page.evaluate(() => window.__nookVault?.dismissSuccess())
    await expect(notice).toBeHidden()
    await page.mouse.up()
    await expect(
      page.getByTestId('apple-passwords-import-result'),
    ).toContainText('Imported 1 items')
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

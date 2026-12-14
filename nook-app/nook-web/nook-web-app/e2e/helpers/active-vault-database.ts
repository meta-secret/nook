import type { Page } from '@playwright/test'

export enum VaultDatabase {
  Baseline = 'nook_db',
  Simple = 'nook_simple_generation_2',
}

/** The running app owns the current layout. Historical fixtures address
 * their original database directly, even when both copies exist. */
export async function activeVaultDatabase(page: Page): Promise<VaultDatabase> {
  const application = await page.evaluate(() => {
    if (
      '__nookConfiguredVaultApplication' in window &&
      typeof window.__nookConfiguredVaultApplication === 'string'
    ) {
      return window.__nookConfiguredVaultApplication
    }
    throw new Error('Vault application hook is unavailable')
  })
  switch (application) {
    case 'simple':
      return VaultDatabase.Simple
    case 'sentinel':
    case 'unified-development':
      return VaultDatabase.Baseline
    default:
      throw new Error('Expected a configured vault application')
  }
}

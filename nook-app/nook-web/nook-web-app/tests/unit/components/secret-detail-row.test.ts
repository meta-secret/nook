import { I18N_KEYS } from '../../../../nook-web-shared/src/generated/i18n-keys'
import { describe, expect, test, vi } from 'vitest'
import { render } from '@testing-library/svelte'
import { SecretType, type NookSecretListItem } from '$lib/nook'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import SecretDetailRow from '$lib/components/SecretDetailRow.svelte'
import { SecretMutationOutcome } from '$lib/vault/secret-operation-failure'
import {
  SecretRevealKind,
  SecretPageInteractionKind,
  type SecretReveal,
} from '$lib/components/secret-vault-state'
import { ok } from 'neverthrow'
import { SecretComponentTestFixture } from './secret-component-test-fixture'

const vault = VaultStateTestFixture.create()
vi.spyOn(vault, 't').mockImplementation((request) =>
  (typeof request === 'string' ? request : request.key) ===
  I18N_KEYS.VaultFieldsNoWebsite
    ? 'Localized no website'
    : typeof request === 'string'
      ? request
      : request.key,
)

const authenticatorItem = SecretComponentTestFixture.listItem({
  id: 'legacy-authenticator',
  type: SecretType.Authenticator,
  issuer: 'Legacy service',
  account: 'alice@example.com',
  backupCodeCount: 2,
})

const decryptedAuthenticator = SecretComponentTestFixture.record({
  totpSecret: 'JBSWY3DPEHPK3PXP',
  algorithm: 'SHA1',
  digits: 6,
  period: 30,
  backupCodes: ['recovery-one', 'recovery-two'],
})

function authenticatorProps(
  reveal: SecretReveal = { kind: SecretRevealKind.Hidden },
) {
  return {
    item: authenticatorItem,
    row: 1,
    expanded: true,
    pageInteraction: SecretPageInteractionKind.Ready,
    reveal,
    onToggleExpand: vi.fn(),
    onToggleReveal: vi.fn(async () => {}),
    onEditItem: vi.fn(async () => {}),
    onDeleteSecret: vi.fn(async () =>
      ok<SecretMutationOutcome.Deleted, never>(SecretMutationOutcome.Deleted),
    ),
    onCopyToClipboard: vi.fn(async () => {}),
    onCopySecret: vi.fn(async () => {}),
    vault,
  }
}

function loginItem(
  websiteUrl: string,
  websiteHost: string,
  username = 'alice@example.com',
): NookSecretListItem {
  return SecretComponentTestFixture.listItem({
    id: 'secret_login',
    type: SecretType.Login,
    displayTitle: websiteUrl,
    groupKey: websiteHost || 'No Website',
    summary: username || websiteUrl,
    websiteUrl,
    websiteHost,
    username,
  })
}

function renderCollapsed(item: NookSecretListItem) {
  return render(SecretDetailRow, {
    item,
    row: 1,
    expanded: false,
    pageInteraction: SecretPageInteractionKind.Ready,
    onToggleExpand: vi.fn(),
    onToggleReveal: vi.fn(async () => {}),
    onEditItem: vi.fn(async () => {}),
    onDeleteSecret: vi.fn(async () =>
      ok<SecretMutationOutcome.Deleted, never>(SecretMutationOutcome.Deleted),
    ),
    onCopyToClipboard: vi.fn(async () => {}),
    onCopySecret: vi.fn(async () => {}),
    vault,
  })
}

function factTexts(view: ReturnType<typeof renderCollapsed>): string[] {
  return view
    .queryAllByTestId('secret-row-fact-text')
    .map((fact) => fact.textContent)
}

describe('SecretDetailRow authenticator recovery codes', () => {
  test('keeps legacy recovery codes masked until reveal, then displays them', async () => {
    const view = render(SecretDetailRow, authenticatorProps())

    expect(
      view.getByTestId('authenticator-backup-codes').textContent,
    ).toContain('••••••••')
    expect(view.queryByText('recovery-one')).not.toBeTruthy()

    await view.rerender(
      authenticatorProps({
        kind: SecretRevealKind.Revealed,
        record: decryptedAuthenticator,
      }),
    )

    expect(view.getByText('recovery-one')).toBeTruthy()
    expect(view.getByText('recovery-two')).toBeTruthy()
  })
})

describe('SecretDetailRow login card title', () => {
  test('uses the domain as the heading, then the account and the website', () => {
    const view = renderCollapsed(
      loginItem('https://www.example.com/login', 'example.com'),
    )

    expect(view.getByTestId('secret-row-heading').textContent).toBe(
      'example.com',
    )
    expect(factTexts(view)).toEqual([
      'alice@example.com',
      'www.example.com/login',
    ])
    expect(view.getByTestId('secret-row-type').textContent).toBe(
      I18N_KEYS.VaultTypesLogin,
    )
  })

  test('localizes the heading when the login has no website', () => {
    const view = renderCollapsed(loginItem('', ''))

    expect(view.getByTestId('secret-row-heading').textContent).toBe(
      'Localized no website',
    )
  })

  test('localizes the heading when a non-empty website has no host', () => {
    const view = renderCollapsed(loginItem('https://', ''))

    expect(view.getByTestId('secret-row-heading').textContent).toBe(
      'Localized no website',
    )
  })

  test('does not repeat a website that is only the heading again', () => {
    for (const url of [
      'https://google.com',
      'https://www.google.com/',
      'Google.com',
    ]) {
      const view = renderCollapsed(loginItem(url, 'google.com', 'ffffff'))

      expect(factTexts(view)).toEqual(['ffffff'])
      view.unmount()
    }
  })

  test('shows a path or another subdomain the heading leaves out', () => {
    const view = renderCollapsed(
      loginItem('https://accounts.google.com/signin', 'google.com', ''),
    )

    expect(view.queryByTestId('secret-row-fact-username')).not.toBeTruthy()
    expect(factTexts(view)).toEqual(['accounts.google.com/signin'])
  })
})

describe('SecretDetailRow list facts', () => {
  test('marks a login with the first letter of its site', () => {
    const view = renderCollapsed(
      loginItem('https://github.com/login', 'github.com'),
    )

    expect(view.getByTestId('secret-row-monogram').textContent).toBe('G')
  })

  test('keeps the type glyph for a login without a site', () => {
    const view = renderCollapsed(loginItem('', ''))

    expect(view.queryByTestId('secret-row-monogram')).not.toBeTruthy()
  })

  test('lists the card number, expiry and holder of a named card', () => {
    const view = renderCollapsed(
      SecretComponentTestFixture.listItem({
        id: 'secret_card',
        type: SecretType.CreditCard,
        title: 'Travel card',
        last4: '4242',
        expirationMonth: '3',
        expirationYear: '2028',
        cardholderName: 'Alice Doe',
      }),
    )

    expect(factTexts(view)).toEqual(['•••• 4242', '03/28', 'Alice Doe'])
  })

  test('adds the size of an attached file', () => {
    const view = renderCollapsed(
      SecretComponentTestFixture.listItem({
        id: 'secret_file',
        type: SecretType.FileAttachment,
        title: 'Passport scan',
        fileName: 'passport.pdf',
        sizeBytes: 2048,
      }),
    )

    expect(factTexts(view)).toEqual(['passport.pdf', '2.0 KB'])
  })

  test('says when an API key expires', () => {
    const view = renderCollapsed(
      SecretComponentTestFixture.listItem({
        id: 'secret_api_key',
        type: SecretType.ApiKey,
        websiteUrl: 'https://api.example.com',
        expiresAt: '2027-03-01',
      }),
    )

    expect(factTexts(view)).toEqual([I18N_KEYS.VaultFieldsRowExpires])
  })

  test('counts the recovery codes of an authenticator', () => {
    const view = renderCollapsed(authenticatorItem)

    expect(factTexts(view)).toEqual([
      'alice@example.com',
      I18N_KEYS.VaultFieldsRowRecoveryCodes,
    ])
  })
})

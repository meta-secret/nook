import { describe, expect, test, vi } from 'vitest'
import { fireEvent, render, waitFor } from '@testing-library/svelte'
import {
  SecretType,
  default_password_generation_options,
  type PasswordGenerationOptions,
} from '$lib/nook'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import AddSecretForm from '$lib/components/AddSecretForm.svelte'
import { SecretTypeSelectionKind } from '$lib/components/secret-form-state'
import { SecretEditorKind } from '$lib/components/secret-vault-state'
import {
  SecretMutationOutcome,
  type SecretOperationResult,
} from '$lib/vault/secret-operation-failure'
import { ok } from 'neverthrow'
import { SecretComponentTestFixture } from './secret-component-test-fixture'

function addedSecret() {
  return ok<SecretMutationOutcome.Added, never>(SecretMutationOutcome.Added)
}

const vault = VaultStateTestFixture.create()
vi.spyOn(vault, 't').mockImplementation((request) =>
  typeof request === 'string' ? request : request.key,
)

const legacyAuthenticator = SecretComponentTestFixture.record({
  id: 'legacy-authenticator',
  type: SecretType.Authenticator,
  issuer: 'Legacy service',
  account: 'alice@example.com',
  websiteUrl: '',
  totpSecret: 'JBSWY3DPEHPK3PXP',
  algorithm: 'SHA256',
  digits: 8,
  period: 45,
  backupCodes: ['recovery-one', 'recovery-two'],
})

function renderLegacyAuthenticatorEditor() {
  const onReplaceSecret = vi
    .fn<
      (request: {
        readonly oldId: string
        readonly type: SecretType
        readonly data: string
      }) => Promise<SecretOperationResult<SecretMutationOutcome.Replaced>>
    >()
    .mockResolvedValue(ok(SecretMutationOutcome.Replaced))
  const view = render(AddSecretForm, {
    vault,
    isSaving: false,
    onAddSecret: vi.fn(async () => addedSecret()),
    onReplaceSecret,
    onGeneratePassword: vi.fn(() => ''),
    onCancel: vi.fn(),
    editor: {
      kind: SecretEditorKind.Editing,
      record: legacyAuthenticator,
    },
    selectedTypeState: {
      kind: SecretTypeSelectionKind.EditingFields,
      itemType: SecretType.Authenticator,
    },
  })
  return { onReplaceSecret, view }
}

function renderNewSecret() {
  const onGeneratePassword = vi
    .fn<(options: PasswordGenerationOptions) => string>()
    .mockReturnValue('rust-generated-password')
  const props = {
    vault,
    isSaving: false,
    onAddSecret: vi.fn(async () => addedSecret()),
    onGeneratePassword,
    onCancel: vi.fn(),
  }
  return { view: render(AddSecretForm, props), onGeneratePassword }
}

describe('AddSecretForm file attachment picker', () => {
  test('shows the file attachment type in the item picker', async () => {
    const { view } = renderNewSecret()

    expect(view.getByTestId('item-type-file-attachment')).toBeTruthy()
    await fireEvent.click(view.getByTestId('item-type-file-attachment'))
    expect(await view.findByTestId('file-attachment-input')).toBeTruthy()
    expect(view.getByTestId('file-attachment-title')).toBeTruthy()
  })
})

describe('AddSecretForm password generation', () => {
  test('passes the Rust-owned default option contract to password generation', async () => {
    const { view, onGeneratePassword } = renderNewSecret()

    await fireEvent.click(view.getByTestId('item-type-login'))
    await fireEvent.click(view.getByTestId('password-generator-toggle'))
    await fireEvent.click(view.getByTestId('generate-password-btn'))

    expect(onGeneratePassword).toHaveBeenCalledWith(
      default_password_generation_options(),
    )
    const secretValue = view.getByTestId('secret-value')
    if (!(secretValue instanceof HTMLInputElement))
      expect.fail('secret value must be an input')
    expect(secretValue.value).toBe('rust-generated-password')
  })

  test('passes edited length and character classes through to generation', async () => {
    const { view, onGeneratePassword } = renderNewSecret()
    await fireEvent.click(view.getByTestId('item-type-login'))
    await fireEvent.click(view.getByTestId('password-generator-toggle'))
    const lengthInput = { target: { value: '39' } }
    await fireEvent.input(view.getByRole('slider'), lengthInput)
    await fireEvent.click(view.getByLabelText('A-Z'))
    await fireEvent.click(view.getByLabelText('0-9'))
    await fireEvent.click(view.getByTestId('generate-password-btn'))

    const defaults = default_password_generation_options()
    const options: PasswordGenerationOptions = {
      length: 39,
      lowercase: defaults.lowercase,
      uppercase: !defaults.uppercase,
      numbers: !defaults.numbers,
      symbols: defaults.symbols,
    }
    expect(onGeneratePassword).toHaveBeenCalledWith(options)
  })

  test('keeps the entered value and autocomplete when revealing and concealing', async () => {
    const { view } = renderNewSecret()
    await fireEvent.click(view.getByTestId('item-type-login'))
    const input = view.getByTestId('secret-value')
    const toggle = view.getByTestId('toggle-password-visibility')
    const edit = { target: { value: 'typed-value' } }
    await fireEvent.input(input, edit)
    expect(input.getAttribute('type')).toBe('password')
    await fireEvent.click(toggle)
    expect(input.getAttribute('type')).toBe('text')
    expect(view.getByDisplayValue(edit.target.value)).toBe(input)
    await fireEvent.click(toggle)
    expect(input.getAttribute('type')).toBe('password')
    expect(input.getAttribute('autocomplete')).toBe('new-password')
    expect(view.getByDisplayValue(edit.target.value)).toBe(input)
  })
})

describe('AddSecretForm note editing', () => {
  test('preserves Markdown source when returning to the editor from preview', async () => {
    const { view } = renderNewSecret()
    await fireEvent.click(view.getByTestId('item-type-secure-note'))
    const edit = { target: { value: '**First** line\nSecond line' } }
    await fireEvent.input(view.getByTestId('secret-value'), edit)
    await fireEvent.click(view.getByTestId('markdown-tab-preview'))
    expect(view.getByTestId('markdown-preview').textContent).toContain('First')
    await fireEvent.click(view.getByTestId('markdown-tab-write'))
    expect(view.getByTestId('secret-value')).toHaveProperty(
      'value',
      edit.target.value,
    )
  })
})

describe('AddSecretForm seed phrase editing', () => {
  test('distributes words and returns focus to the first field on clear', async () => {
    const { view } = renderNewSecret()
    await fireEvent.click(view.getByTestId('item-type-seed-phrase'))
    const first = view.getByTestId('seed-word-1')
    const second = view.getByTestId('seed-word-2')
    const words = { target: { value: 'abandon about' } }
    await fireEvent.input(first, words)
    expect(first).toHaveProperty('value', 'abandon')
    expect(second).toHaveProperty('value', 'about')
    expect(document.activeElement).toBe(view.getByTestId('seed-word-3'))

    const clear = view.getByTestId('seed-phrase-clear-btn')
    await fireEvent.click(clear)
    expect(first).toHaveProperty('value', '')
    expect(second).toHaveProperty('value', '')
    expect(document.activeElement).toBe(first)
    expect(clear).toHaveProperty('disabled', true)
  })
})

describe('AddSecretForm authenticator editing', () => {
  test('preserves hidden settings when only setup-key formatting changes', async () => {
    const { onReplaceSecret, view } = renderLegacyAuthenticatorEditor()

    const setupKey = await view.findByTestId('authenticator-secret')
    await fireEvent.input(setupKey, {
      target: { value: 'jbsw-y3dp ehpk-3pxp====' },
    })
    await fireEvent.click(view.getByTestId('save-secret-btn'))

    await waitFor(() => expect(onReplaceSecret).toHaveBeenCalledTimes(1))
    const [call] = onReplaceSecret.mock.calls
    if (!call) expect.fail('editing must replace the authenticator secret')
    const [request] = call
    expect(request.type).toBe(SecretType.Authenticator)
    expect(request.data).toContain('algorithm: SHA256')
    expect(request.data).toContain('digits: 8')
    expect(request.data).toContain('period: 45')
    expect(request.data).toContain('recovery-one')
    expect(request.data).toContain('recovery-two')
  })

  test('resets hidden protocol settings and recovery codes when the setup key changes', async () => {
    const { onReplaceSecret, view } = renderLegacyAuthenticatorEditor()

    const setupKey = await view.findByTestId('authenticator-secret')
    await fireEvent.input(setupKey, {
      target: { value: 'KRUGS4ZANFZSAYJA' },
    })
    await fireEvent.click(view.getByTestId('save-secret-btn'))

    await waitFor(() => expect(onReplaceSecret).toHaveBeenCalledTimes(1))
    const [call] = onReplaceSecret.mock.calls
    if (!call) expect.fail('editing must replace the authenticator secret')
    const [request] = call
    expect(request.type).toBe(SecretType.Authenticator)
    expect(request.data).toContain('algorithm: SHA1')
    expect(request.data).toContain('digits: 6')
    expect(request.data).toContain('period: 30')
    expect(request.data).not.toContain('recovery-one')
    expect(request.data).not.toContain('recovery-two')
  })
})

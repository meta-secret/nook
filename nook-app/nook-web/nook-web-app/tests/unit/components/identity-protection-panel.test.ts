import { fireEvent, render } from '@testing-library/svelte'
import type { ComponentProps } from 'svelte'
import { describe, expect, test, vi } from 'vitest'
import {
  assess_identity_health,
  NookBrowserExtensionInstallation,
  NookBrowserExtensionMembership,
  NookIdentityNextStep,
  type NookIdentityHealth,
} from '$app-wasm'
import { I18N_KEYS } from '../../../../nook-web-shared/src/generated/i18n-keys'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import IdentityProtectionPanel from '../../../../nook-web-shared/src/vault-app/lib/components/identities/IdentityProtectionPanel.svelte'

type PanelProps = ComponentProps<typeof IdentityProtectionPanel>

const NOT_OFFERED = NookBrowserExtensionInstallation.NotOffered
const NOT_JOINED = NookBrowserExtensionMembership.NotJoined

function renderPanel(
  health: NookIdentityHealth,
  options: Partial<PanelProps> = {},
) {
  const vault = VaultStateTestFixture.create()
  const onAction = vi.fn()
  const props = {
    vault,
    health,
    identityName: 'Personal',
    onAction,
    onClose: vi.fn(),
    ...options,
  } satisfies PanelProps
  return { ...render(IdentityProtectionPanel, props), vault, onAction }
}

describe('identity protection checklist', () => {
  test('a browser-only identity names the risk and leads with a sync provider', async () => {
    const view = renderPanel(
      assess_identity_health(0, 0, 1, 3, NOT_OFFERED, NOT_JOINED),
    )

    expect(view.getByTestId('identity-protection-risk').textContent).toContain(
      view.vault.t(I18N_KEYS.IdentityProtectionRiskLocal),
    )
    const steps = view.getAllByTestId('identity-protection-step')
    expect(steps.map((step) => step.dataset.state)).toEqual(['open', 'blocked'])
    expect(view.getAllByTestId('identity-protection-action')).toHaveLength(1)
    const action = view.getByTestId('identity-protection-action')
    expect(action.textContent).toContain(
      view.vault.t(I18N_KEYS.IdentityProtectionActionAddSync),
    )

    await fireEvent.click(action)
    expect(view.onAction).toHaveBeenCalledWith(
      NookIdentityNextStep.AddSyncProvider,
    )
  })

  test('a kept copy stays ticked while the second device is offered', async () => {
    const view = renderPanel(
      assess_identity_health(1, 1, 1, 3, NOT_OFFERED, NOT_JOINED),
    )

    const steps = view.getAllByTestId('identity-protection-step')
    expect(steps.map((step) => step.dataset.state)).toEqual(['done', 'open'])
    expect(view.getByTestId('identity-protection-risk').textContent).toContain(
      view.vault.t(I18N_KEYS.IdentityProtectionRiskOneDevice),
    )
    const action = view.getByTestId('identity-protection-action')
    expect(action.textContent).toContain(
      view.vault.t(I18N_KEYS.IdentityProtectionActionAddDevice),
    )

    await fireEvent.click(action)
    expect(view.onAction).toHaveBeenCalledWith(NookIdentityNextStep.AddDevice)
  })

  test('a local-folder copy asks for a cloud provider before a device can join', () => {
    const view = renderPanel(
      assess_identity_health(1, 0, 1, 3, NOT_OFFERED, NOT_JOINED),
    )

    expect(
      view.getByTestId('identity-protection-action').textContent,
    ).toContain(view.vault.t(I18N_KEYS.IdentityProtectionActionAddCloud))
    expect(
      view.queryAllByTestId('identity-protection-add-another'),
    ).toHaveLength(0)
  })

  test('a kept copy offers another provider quietly until a second device joins', async () => {
    const view = renderPanel(
      assess_identity_health(1, 1, 1, 3, NOT_OFFERED, NOT_JOINED),
    )

    const another = view.getByTestId('identity-protection-add-another')
    expect(another.textContent).toContain(
      view.vault.t(I18N_KEYS.IdentityProtectionActionAddAnotherSync),
    )
    await fireEvent.click(another)
    expect(view.onAction).toHaveBeenCalledWith(
      NookIdentityNextStep.AddSyncProvider,
    )

    view.unmount()
    const protectedView = renderPanel(
      assess_identity_health(1, 1, 2, 3, NOT_OFFERED, NOT_JOINED),
    )
    expect(
      protectedView.queryAllByTestId('identity-protection-add-another'),
    ).toHaveLength(0)
  })

  test('the browser extension comes last and waits quietly behind the lead step', async () => {
    const view = renderPanel(
      assess_identity_health(
        0,
        0,
        1,
        3,
        NookBrowserExtensionInstallation.NotInstalled,
        NOT_JOINED,
      ),
    )

    const steps = view.getAllByTestId('identity-protection-step')
    expect(steps.map((step) => step.dataset.task)).toEqual([
      'copy',
      'device',
      'extension',
    ])
    expect(steps.map((step) => step.dataset.state)).toEqual([
      'open',
      'blocked',
      'open',
    ])
    // One lead on the journey: the copy. The extension is offered quietly.
    expect(view.getAllByTestId('identity-protection-action')).toHaveLength(1)
    expect(steps[0]?.getAttribute('aria-current')).toBe('step')
    const install = view.getByTestId('identity-protection-later-action')
    expect(install.textContent).toContain(
      view.vault.t(I18N_KEYS.IdentityProtectionActionInstallExtension),
    )
    await fireEvent.click(install)
    expect(view.onAction).toHaveBeenCalledWith(
      NookIdentityNextStep.InstallExtension,
    )
  })

  test('once protected, an installed extension leads with Connect and names no risk', async () => {
    const view = renderPanel(
      assess_identity_health(
        1,
        1,
        2,
        3,
        NookBrowserExtensionInstallation.Installed,
        NOT_JOINED,
      ),
    )

    expect(view.queryAllByTestId('identity-protection-risk')).toHaveLength(0)
    const steps = view.getAllByTestId('identity-protection-step')
    expect(steps.map((step) => step.dataset.state)).toEqual([
      'done',
      'done',
      'open',
    ])
    expect(steps[2]?.textContent).toContain(
      view.vault.t(I18N_KEYS.IdentityProtectionExtensionConnectWhy),
    )
    const connect = view.getByTestId('identity-protection-action')
    expect(connect.textContent).toContain(
      view.vault.t(I18N_KEYS.IdentityProtectionActionConnectExtension),
    )
    await fireEvent.click(connect)
    expect(view.onAction).toHaveBeenCalledWith(
      NookIdentityNextStep.ConnectExtension,
    )
  })

  test('the preview switches sample illustrations locally while a second device is pending', async () => {
    const view = renderPanel(
      assess_identity_health(
        1,
        1,
        1,
        3,
        NookBrowserExtensionInstallation.NotInstalled,
        NOT_JOINED,
      ),
    )
    const extension = view.getAllByTestId('identity-protection-step')[2]
    expect(extension?.textContent).toContain(
      view.vault.t(I18N_KEYS.IdentityProtectionRecommended),
    )
    const sample = view.getByTestId('identity-protection-example')
    expect(sample.textContent).toContain('example.com')
    expect(sample.textContent).toContain('••••••••')
    expect(sample.querySelectorAll('img')).toHaveLength(2)
    expect(sample.textContent).toContain('alex@example.com')
    const preview = view.getByTestId('identity-protection-preview')
    expect(
      preview.querySelector('input, form, a, [contenteditable]'),
    ).toBeFalsy()
    await fireEvent.click(view.getByTestId('identity-protection-preview-save'))
    expect(sample.textContent).not.toContain('••••••••')
    expect(sample.querySelector('[data-example=save]')).toBeTruthy()
    expect(sample.textContent).toContain(
      view.vault.t(I18N_KEYS.IdentityProtectionExampleSave),
    )
    const passkey = view.getByTestId('identity-protection-preview-passkey')
    await fireEvent.click(passkey)
    expect(passkey.getAttribute('aria-pressed')).toBe('true')
    expect(sample.querySelector('[data-example=passkey]')).toBeTruthy()
    expect(sample.textContent).toContain(
      view.vault.t(I18N_KEYS.IdentityProtectionExamplePasskey),
    )
    expect(view.onAction).not.toHaveBeenCalled()
    expect(
      view
        .getAllByTestId('identity-protection-step')
        .map((step) => step.dataset.state),
    ).toEqual(['done', 'open', 'open'])
    await fireEvent.click(view.getByTestId('identity-protection-later-action'))
    expect(view.onAction).toHaveBeenCalledWith(
      NookIdentityNextStep.InstallExtension,
    )
  })

  test('a connected extension stays checked without offering another install', () => {
    const view = renderPanel(
      assess_identity_health(
        1,
        1,
        1,
        3,
        NookBrowserExtensionInstallation.Installed,
        NookBrowserExtensionMembership.Joined,
      ),
    )
    const extension = view.getAllByTestId('identity-protection-step')[2]
    expect(extension?.dataset.state).toBe('done')
    expect(extension?.textContent).toContain(
      view.vault.t(I18N_KEYS.IdentityProtectionExtensionConnected),
    )
    expect(view.queryByTestId('identity-protection-later-action')).toBeFalsy()
    expect(view.queryByTestId('identity-protection-import')).toBeFalsy()
  })

  test('optional import targets the named vault without changing the checklist', async () => {
    const onImport = vi.fn()
    const view = renderPanel(
      assess_identity_health(0, 0, 1, 0, NOT_OFFERED, NOT_JOINED),
      { onImport, importVaultName: 'Workshop' },
    )
    const action = view.getByTestId('identity-protection-import')
    expect(action.textContent).toContain('Workshop')
    expect(action.closest('ol')).toBeFalsy()
    expect(view.queryByTestId('identity-protection-preview')).toBeFalsy()
    await fireEvent.click(action)
    expect(onImport).toHaveBeenCalledOnce()
    expect(view.onAction).not.toHaveBeenCalled()
    expect(view.getAllByTestId('identity-protection-step')).toHaveLength(2)
  })

  test('an import chooser exposes its state and respects busy protection', async () => {
    const onImport = vi.fn()
    const view = renderPanel(
      assess_identity_health(0, 0, 1, 0, NOT_OFFERED, NOT_JOINED),
      {
        onImport,
        importChooser: { id: 'vault-choices', expanded: true },
        busy: true,
      },
    )
    const action = view.getByTestId('identity-protection-import')
    expect(action.getAttribute('aria-controls')).toBe('vault-choices')
    expect(action.getAttribute('aria-expanded')).toBe('true')
    expect(action.hasAttribute('disabled')).toBe(true)
    expect(
      view.getByTestId('identity-protection-action').hasAttribute('disabled'),
    ).toBe(true)
    await fireEvent.click(action)
    expect(onImport).not.toHaveBeenCalled()
  })
})

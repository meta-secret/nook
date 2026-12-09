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

  test('a kept copy names its cloud and offers another provider quietly until a second device joins', async () => {
    const summary = 'Google Drive · owner@example.test'
    const view = renderPanel(
      assess_identity_health(1, 1, 1, 3, NOT_OFFERED, NOT_JOINED),
      { syncSummary: summary },
    )

    expect(
      view.getByTestId('identity-protection-sync-summary').textContent,
    ).toBe(summary)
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

  test('extension and import are independent actions before cloud sync', async () => {
    const onImport = vi.fn()
    const view = renderPanel(
      assess_identity_health(
        0,
        0,
        1,
        3,
        NookBrowserExtensionInstallation.NotInstalled,
        NOT_JOINED,
      ),
      { onImport },
    )

    const anytime = view.getByRole('region', {
      name: view.vault.t(I18N_KEYS.IdentityProtectionAnytimeTitle),
    })
    expect(anytime.querySelectorAll('ul.extras > li')).toHaveLength(2)
    expect(anytime.textContent).toContain(
      view.vault.t(I18N_KEYS.IdentityProtectionAnytimeDetail),
    )
    const importAction = view.getByTestId('identity-protection-import')
    expect(anytime.contains(importAction)).toBe(true)
    await fireEvent.click(importAction)
    expect(onImport).toHaveBeenCalledOnce()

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
    expect(view.getAllByTestId('identity-protection-action')).toHaveLength(1)
    expect(steps[0]?.getAttribute('aria-current')).toBe('step')
    expect(steps[1]?.querySelector('button')).toBeFalsy()
    const install = view.getByRole('button', {
      name: view.vault.t(I18N_KEYS.IdentityProtectionActionInstallExtension),
    })
    // Autologin and the other powers live inside the extension item itself.
    const extensionItem = steps[2]
    if (!extensionItem) throw new Error('expected the extension step')
    expect(extensionItem.textContent).toContain(
      view.vault.t(I18N_KEYS.IdentityProtectionExtensionWhy),
    )
    const autologin = view.getByRole('list', {
      name: view.vault.t(I18N_KEYS.IdentityProtectionExtensionAutologinTitle),
    })
    expect(extensionItem.contains(autologin)).toBe(true)
    const moments = Array.from(autologin.children, (step) => step.textContent)
    ;[
      I18N_KEYS.IdentityProtectionExtensionVisitSite,
      I18N_KEYS.IdentityProtectionExtensionChooseSignIn,
      I18N_KEYS.IdentityProtectionExtensionSignedIn,
    ].forEach((key, index) =>
      expect(moments[index]).toContain(view.vault.t(key)),
    )
    const powers = view.getByRole('list', {
      name: view.vault.t(I18N_KEYS.IdentityProtectionExtensionPowers),
    })
    expect(extensionItem.contains(powers)).toBe(true)
    expect(anytime.querySelectorAll('details')).toHaveLength(0)
    for (const key of [
      I18N_KEYS.IdentityProtectionExtensionSaveTitle,
      I18N_KEYS.IdentityProtectionExtensionGenerateTitle,
      I18N_KEYS.IdentityProtectionExtensionPasskeyTitle,
    ])
      expect(powers.textContent).toContain(view.vault.t(key))
    expect(anytime.contains(install)).toBe(true)
    expect(install.hasAttribute('title')).toBe(false)
    await fireEvent.click(install)
    expect(view.onAction).toHaveBeenCalledWith(
      NookIdentityNextStep.InstallExtension,
    )
  })

  test('an installed extension can still connect after protection is complete', async () => {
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
    const connect = view.getByRole('button', {
      name: view.vault.t(I18N_KEYS.IdentityProtectionActionConnectExtension),
    })
    await fireEvent.click(connect)
    expect(view.onAction).toHaveBeenCalledWith(
      NookIdentityNextStep.ConnectExtension,
    )
  })

  test('the extension explains its benefits and offers only install while a second device is pending', async () => {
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
    expect(extension?.textContent).toContain(
      view.vault.t(I18N_KEYS.IdentityProtectionExtensionWhy),
    )
    expect(extension?.querySelectorAll('button')).toHaveLength(1)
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

  test('optional import comes last without counting toward protection progress', async () => {
    const onImport = vi.fn()
    const view = renderPanel(
      assess_identity_health(0, 0, 1, 0, NOT_OFFERED, NOT_JOINED),
      { onImport, importVaultName: 'Workshop' },
    )
    const action = view.getByRole('button', {
      name: view.vault.t(I18N_KEYS.IdentityProtectionImportPasswords),
      description: /Workshop/,
    })
    expect(action.hasAttribute('title')).toBe(false)
    const items = view.getAllByRole('listitem')
    expect(items).toHaveLength(3)
    expect(items.at(-1)).toBe(action.closest('li'))
    expect(items.at(-1)?.textContent).toContain(
      view.vault.t(I18N_KEYS.CommonOptional),
    )
    const destination = view.getByText('Workshop')
    expect(action.contains(destination)).toBe(true)
    await fireEvent.click(destination)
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

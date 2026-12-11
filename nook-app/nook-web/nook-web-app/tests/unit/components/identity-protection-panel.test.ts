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
const NOT_INSTALLED = NookBrowserExtensionInstallation.NotInstalled
const INSTALLED = NookBrowserExtensionInstallation.Installed
const NOT_JOINED = NookBrowserExtensionMembership.NotJoined
const JOINED = NookBrowserExtensionMembership.Joined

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

type PanelView = ReturnType<typeof renderPanel>

function stepsOf(view: PanelView): HTMLElement[] {
  return view.getAllByTestId('identity-protection-step')
}

function stepAt(view: PanelView, index: number): HTMLElement {
  const step = stepsOf(view)[index]
  if (!step) throw new Error(`expected journey step ${index}`)
  return step
}

/** The header's progress: its text, value, and one rail segment per step. */
function expectProgress(
  view: PanelView,
  done: number,
  places: readonly string[],
): void {
  const text = view.vault.t({
    key: I18N_KEYS.IdentityProtectionRowProgress,
    replacements: { done: String(done), total: String(places.length) },
  })
  const rail = view.getByRole('progressbar', {
    name: view.vault.t(I18N_KEYS.IdentityProtectionProgressLabel),
  })
  expect(rail.getAttribute('aria-valuenow')).toBe(String(done))
  expect(rail.getAttribute('aria-valuemax')).toBe(String(places.length))
  expect(rail.getAttribute('aria-valuetext')).toBe(text)
  expect(
    Array.from(rail.children, (segment) => segment.getAttribute('data-place')),
  ).toEqual(places)
  expect(view.getByTestId('identity-protection').textContent).toContain(text)
}

describe('identity protection journey', () => {
  test('the title names the outcome and the keyring name stays a secondary label', () => {
    const view = renderPanel(
      assess_identity_health(0, 0, 1, 3, NOT_OFFERED, NOT_JOINED),
      { identityName: 'Work keys' },
    )

    const title = view.vault.t(I18N_KEYS.IdentityProtectionPanelTitle)
    const heading = view.getByRole('heading', { level: 2 })
    expect(heading.textContent?.trim()).toBe(title)
    expect(heading.textContent).not.toContain('Work keys')
    const name = view.getByTestId('identity-protection-identity')
    expect(name.textContent?.trim()).toBe('Work keys')
    expect(heading.contains(name)).toBe(false)
  })

  test('a browser-only identity names the risk and leads with a sync provider', async () => {
    const view = renderPanel(
      assess_identity_health(0, 0, 1, 3, NOT_OFFERED, NOT_JOINED),
    )

    expect(view.getByTestId('identity-protection-risk').textContent).toContain(
      view.vault.t(I18N_KEYS.IdentityProtectionRiskLocal),
    )
    expectProgress(view, 0, ['current', 'ahead'])
    expect(stepsOf(view).map((step) => step.dataset.state)).toEqual([
      'open',
      'blocked',
    ])
    expect(stepAt(view, 0).getAttribute('aria-current')).toBe('step')
    expect(stepAt(view, 0).textContent).toContain(
      view.vault.t(I18N_KEYS.IdentityProtectionCopyWhy),
    )
    expect(stepAt(view, 1).querySelector('button')).toBeFalsy()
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

  test('a kept copy folds into one line whose disclosure offers another provider', async () => {
    const summary = 'Google Drive · owner@example.test'
    const view = renderPanel(
      assess_identity_health(1, 1, 1, 3, NOT_OFFERED, NOT_JOINED),
      { syncSummary: summary },
    )

    expectProgress(view, 1, ['done', 'current'])
    expect(stepsOf(view).map((step) => step.dataset.state)).toEqual([
      'done',
      'open',
    ])
    expect(view.getByTestId('identity-protection-risk').textContent).toContain(
      view.vault.t(I18N_KEYS.IdentityProtectionRiskOneDevice),
    )
    const copy = stepAt(view, 0)
    const disclosure = copy.querySelector('details')
    if (!disclosure) throw new Error('expected the finished copy to fold')
    expect(disclosure.open).toBe(false)
    const line = disclosure.querySelector('summary')
    expect(line?.textContent).toContain(
      view.vault.t(I18N_KEYS.IdentityProtectionCopyTitle),
    )
    expect(line?.textContent).toContain(
      view.vault.t(I18N_KEYS.IdentityProtectionDone),
    )
    expect(
      view.getByTestId('identity-protection-sync-summary').textContent,
    ).toBe(summary)
    expect(
      line?.contains(view.getByTestId('identity-protection-sync-summary')),
    ).toBe(true)
    expect(copy.textContent).not.toContain(
      view.vault.t(I18N_KEYS.IdentityProtectionCopyWhy),
    )

    const another = view.getByTestId('identity-protection-add-another')
    expect(line?.contains(another)).toBe(false)
    expect(disclosure.contains(another)).toBe(true)
    expect(another.textContent).toContain(
      view.vault.t(I18N_KEYS.IdentityProtectionActionAddAnotherSync),
    )
    await fireEvent.click(another)
    expect(view.onAction).toHaveBeenCalledWith(
      NookIdentityNextStep.AddSyncProvider,
    )

    const action = view.getByTestId('identity-protection-action')
    expect(stepAt(view, 1).contains(action)).toBe(true)
    expect(action.textContent).toContain(
      view.vault.t(I18N_KEYS.IdentityProtectionActionAddDevice),
    )
    await fireEvent.click(action)
    expect(view.onAction).toHaveBeenCalledWith(NookIdentityNextStep.AddDevice)
  })

  test('a local-folder copy is one plain line while a cloud provider leads', () => {
    const view = renderPanel(
      assess_identity_health(1, 0, 1, 3, NOT_OFFERED, NOT_JOINED),
    )

    expect(
      view.getByTestId('identity-protection-action').textContent,
    ).toContain(view.vault.t(I18N_KEYS.IdentityProtectionActionAddCloud))
    expect(stepAt(view, 0).querySelector('details')).toBeFalsy()
    expect(stepAt(view, 0).textContent).toContain(
      view.vault.t(I18N_KEYS.IdentityProtectionCopyTitle),
    )
    expect(
      view.queryAllByTestId('identity-protection-add-another'),
    ).toHaveLength(0)
  })

  test('without the extension the finish names a synced keyring on every device', () => {
    const view = renderPanel(
      assess_identity_health(1, 1, 2, 3, NOT_OFFERED, NOT_JOINED),
    )

    expectProgress(view, 2, ['done', 'done'])
    expect(
      view.queryAllByTestId('identity-protection-add-another'),
    ).toHaveLength(0)
    expect(
      view.getByTestId('identity-protection').querySelectorAll('details'),
    ).toHaveLength(0)
    expect(view.queryByTestId('identity-protection-action')).toBeFalsy()
    const finish = view.getByTestId('identity-protection-finish')
    expect(finish.dataset.reached).toBe('true')
    expect(finish.textContent).toContain(
      view.vault.t(I18N_KEYS.IdentityProtectionFinishTitle),
    )
    expect(finish.textContent).toContain(
      view.vault.t(I18N_KEYS.IdentityProtectionFinishDetail),
    )
  })

  test('the extension is the third step, doable beside the current one with a smaller action', async () => {
    const view = renderPanel(
      assess_identity_health(0, 0, 1, 3, NOT_INSTALLED, NOT_JOINED),
    )

    expectProgress(view, 0, ['current', 'ahead', 'ahead'])
    expect(stepsOf(view).map((step) => step.dataset.task)).toEqual([
      'copy',
      'device',
      'extension',
    ])
    expect(stepsOf(view).map((step) => step.dataset.state)).toEqual([
      'open',
      'blocked',
      'open',
    ])
    expect(view.getAllByTestId('identity-protection-action')).toHaveLength(1)
    expect(
      stepAt(view, 0).contains(view.getByTestId('identity-protection-action')),
    ).toBe(true)

    const extension = stepAt(view, 2)
    expect(extension.hasAttribute('aria-current')).toBe(false)
    expect(extension.querySelector('.marker')?.textContent?.trim()).toBe('3')
    expect(extension.textContent).toContain(
      view.vault.t(I18N_KEYS.IdentityProtectionExtensionWhy),
    )
    expect(view.queryByTestId('extension-autologin')).toBeFalsy()
    const later = view.getByTestId('identity-protection-later-action')
    expect(extension.contains(later)).toBe(true)
    expect(later.getAttribute('aria-describedby')).toBeTruthy()
    expect(later.textContent).toContain(
      view.vault.t(I18N_KEYS.IdentityProtectionActionInstallExtension),
    )
    expect(
      view.getByTestId('identity-protection-finish').textContent,
    ).toContain(view.vault.t(I18N_KEYS.IdentityProtectionFinishDetailExtension))
    await fireEvent.click(later)
    expect(view.onAction).toHaveBeenCalledWith(
      NookIdentityNextStep.InstallExtension,
    )
  })

  test('the extension leads once both protections are done and shows what it does', async () => {
    const view = renderPanel(
      assess_identity_health(1, 1, 2, 3, NOT_INSTALLED, NOT_JOINED),
    )

    expect(view.queryAllByTestId('identity-protection-risk')).toHaveLength(0)
    expectProgress(view, 2, ['done', 'done', 'current'])
    const extension = stepAt(view, 2)
    expect(extension.getAttribute('aria-current')).toBe('step')
    expect(view.queryByTestId('identity-protection-later-action')).toBeFalsy()
    const action = view.getByTestId('identity-protection-action')
    expect(extension.contains(action)).toBe(true)
    expect(action.textContent).toContain(
      view.vault.t(I18N_KEYS.IdentityProtectionActionInstallExtension),
    )

    const autologin = view.getByRole('list', {
      name: view.vault.t(I18N_KEYS.IdentityProtectionExtensionAutologinTitle),
    })
    expect(extension.contains(autologin)).toBe(true)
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
    expect(extension.contains(powers)).toBe(true)
    for (const key of [
      I18N_KEYS.IdentityProtectionExtensionSaveTitle,
      I18N_KEYS.IdentityProtectionExtensionGenerateTitle,
      I18N_KEYS.IdentityProtectionExtensionPasskeyTitle,
    ])
      expect(powers.textContent).toContain(view.vault.t(key))
    expect(view.getByTestId('identity-protection-finish').dataset.reached).toBe(
      'false',
    )

    await fireEvent.click(action)
    expect(view.onAction).toHaveBeenCalledWith(
      NookIdentityNextStep.InstallExtension,
    )
  })

  test('an installed extension leads with connecting it', async () => {
    const view = renderPanel(
      assess_identity_health(1, 1, 2, 3, INSTALLED, NOT_JOINED),
    )

    expect(stepAt(view, 2).textContent).toContain(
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

  test('a connected extension folds to a done line while the second device leads', () => {
    const view = renderPanel(
      assess_identity_health(1, 1, 1, 3, INSTALLED, JOINED),
    )

    expectProgress(view, 2, ['done', 'current', 'done'])
    const extension = stepAt(view, 2)
    expect(extension.dataset.state).toBe('done')
    expect(extension.querySelector('details')).toBeFalsy()
    expect(extension.textContent).toContain(
      view.vault.t(I18N_KEYS.IdentityProtectionExtensionConnected),
    )
    expect(view.queryByTestId('extension-autologin')).toBeFalsy()
    expect(view.queryByTestId('identity-protection-later-action')).toBeFalsy()
    expect(view.queryByTestId('identity-protection-import')).toBeFalsy()
    expect(stepAt(view, 1).getAttribute('aria-current')).toBe('step')
  })

  test('every step done reaches the finish without an action', () => {
    const view = renderPanel(
      assess_identity_health(1, 1, 2, 3, INSTALLED, JOINED),
    )

    expectProgress(view, 3, ['done', 'done', 'done'])
    expect(view.queryByTestId('identity-protection-action')).toBeFalsy()
    expect(view.queryByTestId('identity-protection-later-action')).toBeFalsy()
    const finish = view.getByTestId('identity-protection-finish')
    expect(finish.dataset.reached).toBe('true')
    expect(finish.textContent).toContain(
      view.vault.t(I18N_KEYS.IdentityProtectionFinishDetailExtension),
    )
  })

  test('optional import follows the journey as one row, not a step', async () => {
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
    expect(action.closest('li')).toBeFalsy()
    const finish = view.getByTestId('identity-protection-finish')
    expect(
      finish.compareDocumentPosition(action) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy()
    expect(action.textContent).toContain(view.vault.t(I18N_KEYS.CommonOptional))
    const destination = view.getByText('Workshop')
    expect(action.contains(destination)).toBe(true)
    await fireEvent.click(destination)
    expect(onImport).toHaveBeenCalledOnce()
    expect(view.onAction).not.toHaveBeenCalled()
    expect(stepsOf(view)).toHaveLength(2)
    expectProgress(view, 0, ['current', 'ahead'])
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

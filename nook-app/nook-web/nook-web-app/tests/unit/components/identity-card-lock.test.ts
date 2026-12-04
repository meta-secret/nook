import {
  assess_identity_health,
  DeviceProtectionStatus,
  NookBrowserExtensionInstallation,
  NookBrowserExtensionMembership,
  NookIdentitySetupState,
} from '$app-wasm'
import { describe, expect, test, vi } from 'vitest'
import { fireEvent, render } from '@testing-library/svelte'
import { tick, type ComponentProps } from 'svelte'
import IdentityCard from '$lib/components/identities/IdentityCard.svelte'
import {
  IdentityCardStatus,
  IdentityKeyKind,
  IdentityVaultRowState,
  type IdentityCardView,
} from '$lib/components/identities/identity-card-model'
import { err, ok } from 'neverthrow'
import { IdentityActionOutcome } from '$lib/vault/identity-control.svelte'
import {
  VaultStorageFailure,
  VaultStorageFailureKind,
} from '$lib/runtime/storage-failure'
import { WorkspaceSection } from '$lib/vault/state/ui.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import en from '../../../../../nook-platform/nook-app-common/locales/en.json' with { type: 'json' }
import ru from '../../../../../nook-platform/nook-app-common/locales/ru.json' with { type: 'json' }

function card(status: IdentityCardStatus): IdentityCardView {
  const view: IdentityCardView = {
    identityId: 'identity-personal',
    label: 'Personal',
    monogram: 'P',
    fingerprint: [],
    setupState: NookIdentitySetupState.Established,
    keyCount: 1,
    keyKind: IdentityKeyKind.Passkey,
    status,
    current: true,
    vaults: [
      {
        storeId: 'store-qwe',
        label: 'qwe',
        state: IdentityVaultRowState.Available,
      },
    ],
  }
  return view
}

function renderCard(status: IdentityCardStatus, preview = false) {
  const props: ComponentProps<typeof IdentityCard> = {
    vault: VaultStateTestFixture.create(),
    card: card(status),
    preview,
    onOpenVault: () => {},
  }
  return render(IdentityCard, props)
}

describe('identity card on lock', () => {
  test.each([IdentityCardStatus.Locked, IdentityCardStatus.Elsewhere])(
    'folds its unlocked-only panels away and keeps the vaults (%s)',
    (status) => {
      const view = renderCard(status)

      expect(view.queryByTestId('identity-card-fold')).toBeTruthy()
      expect(view.getByTestId('identity-vault-row').textContent).toContain(
        'qwe',
      )
    },
  )

  test('an unlocked card has nothing to fold', () => {
    const view = renderCard(IdentityCardStatus.Unlocked)

    expect(view.queryByTestId('identity-card-fold')).not.toBeTruthy()
  })

  test('the first-run preview stays still', () => {
    const view = renderCard(IdentityCardStatus.Locked, true)

    expect(view.queryByTestId('identity-card-fold')).not.toBeTruthy()
    expect(view.queryByTestId('identity-card-locked')).toBeFalsy()
  })
})

describe('identity card rows that need the unlocked identity', () => {
  function renderCurrent(status: IdentityCardStatus) {
    const props: ComponentProps<typeof IdentityCard> = {
      vault: VaultStateTestFixture.create(),
      card: card(status),
      canAddVault: true,
      onOpenVault: () => {},
      onManageSection: () => {},
    }
    return render(IdentityCard, props)
  }

  test('a locked card keeps only its header and vaults', () => {
    const view = renderCurrent(IdentityCardStatus.Locked)

    expect(view.queryByTestId('identity-overview-toggle')).not.toBeTruthy()
    expect(view.queryByTestId('identity-new-vault')).not.toBeTruthy()
    expect(view.getByTestId('identity-vault-row')).toBeTruthy()
  })

  test('an unlocked card offers one Identity panel and New vault', () => {
    const view = renderCurrent(IdentityCardStatus.Unlocked)

    expect(view.getByTestId('identity-overview-toggle')).toBeTruthy()
    // Overview and Manage are one panel now: no separate menu row.
    expect(view.queryAllByTestId('identity-manage')).toHaveLength(0)
    expect(view.getByTestId('identity-new-vault')).toBeTruthy()
  })
})

describe('vault panel beside the identity card', () => {
  function renderCard(status: IdentityCardStatus) {
    const vault = VaultStateTestFixture.create()
    const onSelectVault = vi.fn()
    const onUnlockVault = vi.fn()
    const props: ComponentProps<typeof IdentityCard> = {
      vault,
      card: card(status),
      onOpenVault: () => {},
      onSelectVault,
      onUnlockVault,
    }
    const view = render(IdentityCard, props)
    return { vault, view, onSelectVault, onUnlockVault }
  }

  test('an unlocked identity opens a vault in place as its panel opens: no Open vault step', async () => {
    const { vault, view, onSelectVault, onUnlockVault } = renderCard(
      IdentityCardStatus.Unlocked,
    )

    await fireEvent.click(view.getByTestId('identity-vault-row'))

    expect(vault.vaultPanelStoreId).toBe('store-qwe')
    expect(onUnlockVault).toHaveBeenCalledExactlyOnceWith('store-qwe')
    expect(onSelectVault).not.toHaveBeenCalled()
    expect(view.queryByTestId('vault-panel-unlock')).not.toBeTruthy()
  })

  test('Unlock on the card with a vault panel open opens that vault once the identity is unlocked', async () => {
    const vault = VaultStateTestFixture.create()
    vault.vaultPanelStoreId = 'store-qwe'
    const onUnlockVault = vi.fn()
    const props: ComponentProps<typeof IdentityCard> = {
      vault,
      card: card(IdentityCardStatus.Locked),
      onOpenVault: () => {},
      onUnlockVault,
      onUnlock: async () => {
        // The identity unlocks before Unlock settles.
        await view.rerender({ card: card(IdentityCardStatus.Unlocked) })
      },
    }
    const view = render(IdentityCard, props)

    await fireEvent.click(view.getByTestId('identity-unlock'))
    await tick()

    expect(onUnlockVault).toHaveBeenCalledExactlyOnceWith('store-qwe')
  })

  test('an identity unlocked by anything else opens no extra vault', async () => {
    const { vault, view, onUnlockVault } = renderCard(IdentityCardStatus.Locked)
    vault.vaultPanelStoreId = 'store-qwe'
    await tick()

    await view.rerender({ card: card(IdentityCardStatus.Unlocked) })

    expect(onUnlockVault).not.toHaveBeenCalled()
  })

  test('a locked identity selects the vault and asks for its key in the panel', async () => {
    const { view, onSelectVault, onUnlockVault } = renderCard(
      IdentityCardStatus.Locked,
    )

    await fireEvent.click(view.getByTestId('identity-vault-row'))

    expect(onSelectVault).toHaveBeenCalledExactlyOnceWith('store-qwe')
    expect(onUnlockVault).not.toHaveBeenCalled()
    await fireEvent.click(view.getByTestId('vault-panel-unlock'))
    expect(onUnlockVault).toHaveBeenCalledExactlyOnceWith('store-qwe')
  })
})

describe('identity card unlock', () => {
  test.each([en, ru])(
    'quick help follows the browser’s protection and leaves the only unlock action on the card',
    async (locale) => {
      const vault = VaultStateTestFixture.create()
      vault.translations = JSON.stringify(locale)
      vault.deviceProtectionStatus = DeviceProtectionStatus.Pin
      const onUnlock = vi.fn()
      const props: ComponentProps<typeof IdentityCard> = {
        vault,
        card: card(IdentityCardStatus.Locked),
        onOpenVault: () => {},
        onUnlock,
      }
      const view = render(IdentityCard, props)
      const copy = locale.workspace
      const help = view.getByRole('region', { name: copy.quick_help })
      expect(help.querySelector('form, input')).toBeFalsy()
      expect(view.getAllByRole('tab')).toHaveLength(3)
      expect(view.getByRole('tabpanel').textContent).toContain(
        copy.unlock_help_pin,
      )
      for (const [label, question, first, second] of [
        [
          copy.section_vaults,
          copy.missing_vault,
          copy.missing_vault_hint,
          copy.missing_vault_choose,
        ],
        [
          copy.section_devices,
          copy.lost_device,
          copy.lost_device_hint,
          copy.lost_device_remove,
        ],
        [
          locale.nav.devices_access,
          copy.unlock_help,
          copy.unlock_help_pin,
          copy.unlock_help_pin_enter,
        ],
      ] as const) {
        const tab = view.getByRole('tab', { name: label })
        await fireEvent.click(tab)
        const panel = view.getByRole('tabpanel')
        expect(tab.getAttribute('aria-controls')).toBe(panel.id)
        expect(panel.getAttribute('aria-labelledby')).toBe(tab.id)
        expect(panel.textContent).toContain(question)
        expect(
          Array.from(
            panel.querySelectorAll('ol > li'),
            (step) => step.textContent,
          ),
        ).toEqual([first, second])
        expect(panel.textContent?.includes(copy.lost_device_caution)).toBe(
          label === copy.section_devices,
        )
      }
      expect(onUnlock).not.toHaveBeenCalled()
      expect(view.getAllByTestId('identity-unlock')).toHaveLength(1)
      const unlock = view.getByRole('button', { name: copy.unlock })
      expect(unlock.closest('.nk-card-actions')).toBeTruthy()
      await fireEvent.click(unlock)
      expect(onUnlock).toHaveBeenCalledExactlyOnceWith('identity-personal')

      vault.deviceProtectionStatus = DeviceProtectionStatus.Passkey
      await view.rerender({ busy: true })
      expect(unlock.hasAttribute('disabled')).toBe(true)
      expect(view.getByTestId('identity-unlock-help').textContent).toContain(
        copy.unlock_help_passkey,
      )
      expect(view.getByTestId('identity-unlock-help').textContent).toContain(
        copy.unlock_help_passkey_choose,
      )

      vault.deviceProtectionStatus = DeviceProtectionStatus.Loading
      await tick()
      expect(view.getByTestId('identity-unlock').textContent?.trim()).toBe(
        copy.unlock,
      )
      expect(view.getByTestId('identity-unlock-help').textContent).toContain(
        copy.unlock_help_profile,
      )
      expect(view.getByTestId('identity-unlock-help').textContent).toContain(
        copy.unlock_help_profile_retry,
      )
      await view.rerender({
        card: card(IdentityCardStatus.Unlocked),
        busy: false,
      })
      expect(view.queryByTestId('identity-card-locked')).toBeFalsy()
      await view.rerender({ card: card(IdentityCardStatus.Locked) })
      expect(view.getByTestId('identity-card-locked')).toBeTruthy()
    },
  )

  test('quick help moves selection and keyboard focus together and wraps at both ends', async () => {
    const { view, onUnlock } = renderLocked(
      IdentityCardStatus.Locked,
      'store-qwe',
    )
    const tabs = view.getAllByRole('tab')
    expect(view.getByRole('tablist').getAttribute('aria-orientation')).toBe(
      'horizontal',
    )
    const first = view.getByRole('tab', { selected: true })
    expect(first).toBe(tabs[0])
    first.focus()
    for (const key of ['ArrowUp', 'ArrowDown']) {
      const scroll = new KeyboardEvent('keydown', {
        key,
        bubbles: true,
        cancelable: true,
      })
      await fireEvent(first, scroll)
      expect(scroll.defaultPrevented).toBe(false)
      expect(view.getByRole('tab', { selected: true })).toBe(first)
      expect(document.activeElement).toBe(first)
    }
    for (const [key, index] of [
      ['ArrowLeft', 2],
      ['ArrowRight', 0],
      ['ArrowRight', 1],
      ['ArrowLeft', 0],
      ['End', 2],
      ['Home', 0],
    ] as const) {
      await fireEvent.keyDown(view.getByRole('tab', { selected: true }), {
        key,
      })
      const active = view.getByRole('tab', { selected: true })
      expect(active).toBe(tabs[index])
      expect(document.activeElement).toBe(active)
      expect(tabs.filter((tab) => tab.tabIndex === 0)).toEqual([active])
      expect(view.getByRole('tabpanel').id).toBe(
        active.getAttribute('aria-controls'),
      )
    }
    expect(onUnlock).not.toHaveBeenCalled()
  })

  test('the vault panel takes precedence and closes back to one unlock action', async () => {
    const { view } = renderLocked(IdentityCardStatus.Locked, 'store-qwe')
    await fireEvent.click(view.getByTestId('identity-vault-row'))
    expect(view.getByTestId('identity-card-vault')).toBeTruthy()
    expect(view.queryByTestId('identity-card-locked')).toBeFalsy()
    await fireEvent.click(view.getByTestId('identity-vault-row'))
    expect(view.getByTestId('identity-card-locked')).toBeTruthy()
    expect(view.getAllByTestId('identity-unlock')).toHaveLength(1)
  })

  function renderLocked(status: IdentityCardStatus, selectedStoreId: string) {
    const onUnlock = vi.fn()
    const props: ComponentProps<typeof IdentityCard> = {
      vault: VaultStateTestFixture.create(),
      card: card(status),
      selectedStoreId,
      onOpenVault: () => {},
      onUnlock,
    }
    return { view: render(IdentityCard, props), onUnlock }
  }

  test('a card keyed on this browser unlocks the identity with its key', async () => {
    const { view, onUnlock } = renderLocked(
      IdentityCardStatus.Locked,
      'store-qwe',
    )

    await fireEvent.click(view.getByTestId('identity-unlock'))

    expect(onUnlock).toHaveBeenCalledWith('identity-personal')
  })

  test('a card of another installation offers no unlock: its key is not on this browser', () => {
    const { view } = renderLocked(IdentityCardStatus.Elsewhere, 'store-qwe')

    expect(view.queryByTestId('identity-unlock')).not.toBeTruthy()
  })
})

describe('identity card width beside a vault panel', () => {
  test('spreads across its row while a vault panel is open beside it', async () => {
    const view = renderCard(IdentityCardStatus.Unlocked)
    const article = view.getByTestId('identity-card')
    expect(article.dataset.spread).toBe('false')

    await fireEvent.click(view.getByTestId('identity-vault-row'))
    await tick()
    expect(article.dataset.spread).toBe('true')

    await fireEvent.click(view.getByTestId('identity-vault-row'))
    await tick()
    expect(article.dataset.spread).toBe('false')
  })
})

describe('a vault of the unlocked keyring that is not on this browser', () => {
  /** The same card once the vault opened from its provider. */
  function openCard(): IdentityCardView {
    return {
      ...card(IdentityCardStatus.Unlocked),
      vaults: [
        {
          storeId: 'store-qwe',
          label: 'Travel',
          state: IdentityVaultRowState.Open,
        },
      ],
    }
  }

  function renderAway(status: IdentityCardStatus) {
    const vault = VaultStateTestFixture.create()
    const view: IdentityCardView = {
      ...card(status),
      vaults: [
        {
          storeId: 'store-qwe',
          label: 'store-qwe',
          state: IdentityVaultRowState.Unavailable,
        },
      ],
    }
    const props: ComponentProps<typeof IdentityCard> = {
      vault,
      card: view,
      onOpenVault: () => {},
    }
    return { vault, view: render(IdentityCard, props) }
  }

  test('opens from the sync provider as its row is picked and keeps its panel on the keyrings page', async () => {
    const { vault, view } = renderAway(IdentityCardStatus.Unlocked)
    const openVault = vi
      .spyOn(vault.identityControl, 'openVault')
      .mockResolvedValue(ok(IdentityActionOutcome.Completed))
    const openSection = vi.spyOn(vault, 'openSection').mockReturnValue()

    await fireEvent.click(view.getByTestId('identity-vault-row'))
    await tick()

    expect(openVault).toHaveBeenCalledExactlyOnceWith('store-qwe')
    expect(openSection).toHaveBeenCalledExactlyOnceWith(
      WorkspaceSection.Identities,
    )
    expect(vault.vaultPanelStoreId).toBe('store-qwe')
    // No panel for it until it is open: no Open step from the provider.
    expect(view.queryByTestId('vault-panel-beside')).not.toBeTruthy()

    await view.rerender({ card: openCard() })
    expect(view.getByTestId('vault-panel-beside')).toBeTruthy()
    expect(view.getByTestId('vault-panel-open')).toBeTruthy()
  })

  test('a failed open says why', async () => {
    const { vault, view } = renderAway(IdentityCardStatus.Unlocked)
    vi.spyOn(vault.identityControl, 'openVault').mockResolvedValue(
      err(new VaultStorageFailure(VaultStorageFailureKind.OperationFailed)),
    )
    vi.spyOn(vault, 'openSection').mockReturnValue()

    await fireEvent.click(view.getByTestId('identity-vault-row'))
    await tick()

    expect(vault.errorMsg).not.toBe('')
    expect(vault.vaultPanelStoreId).toBe('')
    expect(view.queryByTestId('vault-panel-beside')).not.toBeTruthy()
  })
})

describe('setup guide on the active keyring', () => {
  type Props = ReturnType<typeof guide>
  function guide() {
    return {
      vault: VaultStateTestFixture.create(),
      card: card(IdentityCardStatus.Unlocked),
      health: assess_identity_health(
        0,
        0,
        1,
        3,
        NookBrowserExtensionInstallation.NotOffered,
        NookBrowserExtensionMembership.NotJoined,
      ),
      onOpenVault: vi.fn(),
      onManageVault: vi.fn(),
      onProtect: vi.fn(),
    }
  }

  test('dismissal lasts through a health refresh until the next unlock', async () => {
    const props = guide()
    const view = render(IdentityCard, props)
    const toggle = view.getByTestId('identity-protection-toggle')
    expect(toggle.getAttribute('aria-expanded')).toBe('true')
    await fireEvent.click(view.getByTestId('identity-protection-close'))
    await tick()
    expect(document.activeElement).toBe(toggle)
    const refreshed: Props = { ...guide(), vault: props.vault }
    await view.rerender(refreshed)
    expect(toggle.getAttribute('aria-expanded')).toBe('false')
    const locked: Props = { ...props, card: card(IdentityCardStatus.Locked) }
    await view.rerender(locked)
    expect(view.queryByTestId('identity-protection-toggle')).toBeFalsy()
    await view.rerender(props)
    expect(view.getByTestId('identity-card-protection')).toBeTruthy()
  })

  test('viewing vault details while locked does not dismiss the next unlock guide', async () => {
    const props = guide()
    const locked: Props = { ...props, card: card(IdentityCardStatus.Locked) }
    const view = render(IdentityCard, locked)
    await fireEvent.click(view.getByTestId('identity-vault-row'))
    await fireEvent.click(view.getByTestId('vault-panel-close'))
    expect(view.getByTestId('identity-card-locked')).toBeTruthy()
    await view.rerender(props)
    expect(view.getByTestId('identity-card-protection')).toBeTruthy()
  })

  test('a complete keyring has no guide or toggle', () => {
    const props: Props = {
      ...guide(),
      health: assess_identity_health(
        1,
        1,
        2,
        3,
        NookBrowserExtensionInstallation.Installed,
        NookBrowserExtensionMembership.Joined,
      ),
    }
    expect(props.health.isComplete).toBe(true)
    const view = render(IdentityCard, props)
    expect(view.queryByTestId('identity-protection-toggle')).toBeFalsy()
    expect(view.queryByTestId('identity-card-protection')).toBeFalsy()
  })

  test('a vault panel takes priority, while another keyring’s stale selection does not', async () => {
    const props = guide()
    props.vault.vaultPanelStoreId = 'store-qwe'
    const view = render(IdentityCard, props)
    expect(view.queryByTestId('identity-card-protection')).toBeFalsy()
    props.vault.vaultPanelStoreId = 'store-other'
    await tick()
    expect(view.getByTestId('identity-card-protection')).toBeTruthy()
  })

  test('a checklist action that stays on the dashboard keeps the guide visible', async () => {
    const props = guide()
    const view = render(IdentityCard, props)
    await fireEvent.click(view.getByTestId('identity-protection-action'))
    expect(props.onProtect).toHaveBeenCalledOnce()
    expect(view.getByTestId('identity-card-protection')).toBeTruthy()
  })

  test('offers only the named open vault when another vault is available', async () => {
    const base = guide()
    const props: Props = {
      ...base,
      card: {
        ...base.card,
        vaults: [
          ...base.card.vaults,
          {
            storeId: 'store-two',
            label: 'Work',
            state: IdentityVaultRowState.Open,
          },
        ],
      },
    }
    const view = render(IdentityCard, props)
    const button = view.getByTestId('identity-protection-import')
    expect(button.textContent).toContain('Work')
    await fireEvent.click(button)
    expect(props.onManageVault).toHaveBeenCalledExactlyOnceWith({
      identityId: props.card.identityId,
      storeId: 'store-two',
      section: WorkspaceSection.Import,
    })
  })

  test('without an open vault, asks which local vault should receive the import', async () => {
    const base = guide()
    const props: Props = {
      ...base,
      card: {
        ...base.card,
        vaults: [
          ...base.card.vaults,
          {
            storeId: 'store-two',
            label: 'qwe',
            state: IdentityVaultRowState.Available,
          },
        ],
      },
    }
    const view = render(IdentityCard, props)
    const button = view.getByTestId('identity-protection-import')
    expect(button.getAttribute('aria-expanded')).toBe('false')
    await fireEvent.click(button)
    expect(button.getAttribute('aria-expanded')).toBe('true')
    expect(props.onManageVault).not.toHaveBeenCalled()
    const target = view.getByRole('button', { name: /qwe · store-two/ })
    await fireEvent.click(target)
    expect(props.onManageVault).toHaveBeenCalledExactlyOnceWith({
      identityId: props.card.identityId,
      storeId: 'store-two',
      section: WorkspaceSection.Import,
    })
  })

  test('without a local vault there is no import destination', () => {
    const base = guide()
    const props: Props = { ...base, card: { ...base.card, vaults: [] } }
    const view = render(IdentityCard, props)
    expect(view.queryByTestId('identity-protection-import')).toBeFalsy()
  })
})

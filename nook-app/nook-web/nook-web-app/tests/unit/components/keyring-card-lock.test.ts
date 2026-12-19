import {
  assess_keyring_health,
  DeviceProtectionStatus,
  NookBrowserExtensionInstallation,
  NookBrowserExtensionMembership,
  NookKeyringSetupState,
  KeyringKeyKind,
} from '$app-wasm'
import { describe, expect, test, vi } from 'vitest'
import { fireEvent, render } from '@testing-library/svelte'
import { tick, type ComponentProps } from 'svelte'
import KeyringCard from '$lib/components/keyrings/KeyringCard.svelte'
import {
  KeyringCardStatus,
  KeyringVaultRowState,
  type KeyringCardView,
} from '$lib/components/keyrings/keyring-card-model'
import { err, ok } from 'neverthrow'
import { KeyringActionOutcome } from '$lib/vault/keyring-control.svelte'
import { NativeVaultStorageFailure } from '$lib/runtime/storage-failure'
import { WorkspaceSection } from '$lib/vault/state/ui.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import { en, ru } from '../../fixtures/locales'
import { I18N_KEYS } from '../../../../nook-web-shared/src/generated/i18n-keys'

function card(status: KeyringCardStatus): KeyringCardView {
  const view: KeyringCardView = {
    keyringId: 'keyring-personal',
    label: 'Personal',
    monogram: 'P',
    fingerprint: [],
    setupState: NookKeyringSetupState.Established,
    keyCount: 1,
    keyKind: KeyringKeyKind.Passkey,
    status,
    current: true,
    vaults: [
      {
        storeId: 'store-qwe',
        label: 'qwe',
        state: KeyringVaultRowState.Available,
      },
    ],
  }
  return view
}

function renderCard(status: KeyringCardStatus, preview = false) {
  const props: ComponentProps<typeof KeyringCard> = {
    vault: VaultStateTestFixture.create(),
    card: card(status),
    preview,
    onOpenVault: () => {},
  }
  return render(KeyringCard, props)
}

describe('keyring card on lock', () => {
  test.each([KeyringCardStatus.Locked, KeyringCardStatus.Elsewhere])(
    'folds its unlocked-only panels away and keeps the vaults (%s)',
    (status) => {
      const view = renderCard(status)

      expect(view.queryByTestId('keyring-card-fold')).toBeTruthy()
      expect(view.getByTestId('keyring-vault-row').textContent).toContain('qwe')
    },
  )

  test('an unlocked card has nothing to fold', () => {
    const view = renderCard(KeyringCardStatus.Unlocked)

    expect(view.queryByTestId('keyring-card-fold')).not.toBeTruthy()
  })

  test('the first-run preview stays still', () => {
    const view = renderCard(KeyringCardStatus.Locked, true)

    expect(view.queryByTestId('keyring-card-fold')).not.toBeTruthy()
    expect(view.queryByTestId('keyring-card-locked')).toBeFalsy()
  })
})

describe('keyring card rows that need the unlocked keyring', () => {
  function renderCurrent(status: KeyringCardStatus) {
    const props: ComponentProps<typeof KeyringCard> = {
      vault: VaultStateTestFixture.create(),
      card: card(status),
      canAddVault: true,
      onOpenVault: () => {},
      onManageSection: () => {},
    }
    return render(KeyringCard, props)
  }

  test('a locked card keeps only its header and vaults', () => {
    const view = renderCurrent(KeyringCardStatus.Locked)

    expect(view.queryByTestId('keyring-overview-toggle')).not.toBeTruthy()
    expect(view.queryByTestId('keyring-new-vault')).not.toBeTruthy()
    expect(view.getByTestId('keyring-vault-row')).toBeTruthy()
  })

  test('an unlocked card offers one Keyring panel and New vault', () => {
    const view = renderCurrent(KeyringCardStatus.Unlocked)

    expect(view.getByTestId('keyring-overview-toggle')).toBeTruthy()
    // Overview and Manage are one panel now: no separate menu row.
    expect(view.queryAllByTestId('keyring-manage')).toHaveLength(0)
    expect(view.getByTestId('keyring-new-vault')).toBeTruthy()
  })
})

describe('vault panel beside the keyring card', () => {
  function renderCard(status: KeyringCardStatus) {
    const vault = VaultStateTestFixture.create()
    const onSelectVault = vi.fn()
    const onUnlockVault = vi.fn()
    const props: ComponentProps<typeof KeyringCard> = {
      vault,
      card: card(status),
      onOpenVault: () => {},
      onSelectVault,
      onUnlockVault,
    }
    const view = render(KeyringCard, props)
    return { vault, view, onSelectVault, onUnlockVault }
  }

  test('an unlocked keyring opens a vault in place as its panel opens: no Open vault step', async () => {
    const { vault, view, onSelectVault, onUnlockVault } = renderCard(
      KeyringCardStatus.Unlocked,
    )

    await fireEvent.click(view.getByTestId('keyring-vault-row'))

    expect(vault.vaultPanelStoreId).toBe('store-qwe')
    expect(onUnlockVault).toHaveBeenCalledExactlyOnceWith('store-qwe')
    expect(onSelectVault).not.toHaveBeenCalled()
    expect(view.queryByTestId('vault-panel-unlock')).not.toBeTruthy()
  })

  test('Unlock on the card with a vault panel open opens that vault once the keyring is unlocked', async () => {
    const vault = VaultStateTestFixture.create()
    vault.vaultPanelStoreId = 'store-qwe'
    const onUnlockVault = vi.fn()
    const props: ComponentProps<typeof KeyringCard> = {
      vault,
      card: card(KeyringCardStatus.Locked),
      onOpenVault: () => {},
      onUnlockVault,
      onUnlock: async () => {
        // The keyring unlocks before Unlock settles.
        await view.rerender({ card: card(KeyringCardStatus.Unlocked) })
      },
    }
    const view = render(KeyringCard, props)

    await fireEvent.click(view.getByTestId('keyring-unlock'))
    await tick()

    expect(onUnlockVault).toHaveBeenCalledExactlyOnceWith('store-qwe')
  })

  test('a keyring unlocked by anything else opens no extra vault', async () => {
    const { vault, view, onUnlockVault } = renderCard(KeyringCardStatus.Locked)
    vault.vaultPanelStoreId = 'store-qwe'
    await tick()

    await view.rerender({ card: card(KeyringCardStatus.Unlocked) })

    expect(onUnlockVault).not.toHaveBeenCalled()
  })

  test('a locked keyring selects the vault and asks for its key in the panel', async () => {
    const { view, onSelectVault, onUnlockVault } = renderCard(
      KeyringCardStatus.Locked,
    )

    await fireEvent.click(view.getByTestId('keyring-vault-row'))

    expect(onSelectVault).toHaveBeenCalledExactlyOnceWith('store-qwe')
    expect(onUnlockVault).not.toHaveBeenCalled()
    await fireEvent.click(view.getByTestId('vault-panel-unlock'))
    expect(onUnlockVault).toHaveBeenCalledExactlyOnceWith('store-qwe')
  })
})

describe('keyring card unlock', () => {
  test.each([en, ru])(
    'the locked tip follows protection and opens Help without unlocking',
    async (locale) => {
      const vault = VaultStateTestFixture.create()
      vault.translations = JSON.stringify(locale)
      vault.deviceProtectionStatus = DeviceProtectionStatus.Passkey
      const openHelp = vi.spyOn(vault, 'openHelp').mockReturnValue()
      const onUnlock = vi.fn()
      const props: ComponentProps<typeof KeyringCard> = {
        vault,
        card: card(KeyringCardStatus.Locked),
        onOpenVault: () => {},
        onUnlock,
      }
      const view = render(KeyringCard, props)
      const copy = locale.workspace
      const tip = view.getByRole('region', { name: copy.tip_passkey_title })
      expect(
        tip.querySelector('form, input, details, ol, [role=tablist]'),
      ).toBeFalsy()
      expect(tip.querySelectorAll('button')).toHaveLength(1)
      expect(tip.textContent).toContain(copy.tip_passkey)
      expect(
        view.getByTestId('keyring-tip-art').getAttribute('aria-hidden'),
      ).toBe('true')
      await fireEvent.click(
        view.getByRole('button', { name: copy.tip_open_help }),
      )
      expect(openHelp).toHaveBeenCalledOnce()
      expect(onUnlock).not.toHaveBeenCalled()
      expect(view.getAllByTestId('keyring-unlock')).toHaveLength(1)
      const unlock = view.getByRole('button', { name: copy.unlock })
      expect(unlock.closest('.nk-card-actions')).toBeTruthy()
      await fireEvent.click(unlock)
      expect(onUnlock).toHaveBeenCalledExactlyOnceWith('keyring-personal')

      await view.rerender({ busy: true })
      expect(unlock.hasAttribute('disabled')).toBe(true)
      expect(
        view.getByRole('region', { name: copy.tip_passkey_title }).textContent,
      ).toContain(copy.tip_passkey)

      vault.deviceProtectionStatus = DeviceProtectionStatus.Loading
      await tick()
      expect(
        view.getByRole('region', { name: copy.tip_profile_title }).textContent,
      ).toContain(copy.tip_profile)
      await view.rerender({
        card: card(KeyringCardStatus.Unlocked),
        busy: false,
      })
      expect(view.queryByTestId('keyring-card-locked')).toBeFalsy()
      await view.rerender({ card: card(KeyringCardStatus.Locked) })
      expect(view.getByTestId('keyring-card-locked')).toBeTruthy()
    },
  )

  test('the vault panel takes precedence and closes back to one unlock action', async () => {
    const { view } = renderLocked(KeyringCardStatus.Locked, 'store-qwe')
    await fireEvent.click(view.getByTestId('keyring-vault-row'))
    expect(view.getByTestId('keyring-card-vault')).toBeTruthy()
    expect(view.queryByTestId('keyring-card-locked')).toBeFalsy()
    await fireEvent.click(view.getByTestId('keyring-vault-row'))
    expect(view.getByTestId('keyring-card-locked')).toBeTruthy()
    expect(view.getAllByTestId('keyring-unlock')).toHaveLength(1)
  })

  function renderLocked(status: KeyringCardStatus, selectedStoreId: string) {
    const onUnlock = vi.fn()
    const props: ComponentProps<typeof KeyringCard> = {
      vault: VaultStateTestFixture.create(),
      card: card(status),
      selectedStoreId,
      onOpenVault: () => {},
      onUnlock,
    }
    return { view: render(KeyringCard, props), onUnlock }
  }

  test('a card keyed on this browser unlocks the keyring with its key', async () => {
    const { view, onUnlock } = renderLocked(
      KeyringCardStatus.Locked,
      'store-qwe',
    )

    await fireEvent.click(view.getByTestId('keyring-unlock'))

    expect(onUnlock).toHaveBeenCalledWith('keyring-personal')
  })

  test('a card of another installation offers no unlock: its key is not on this browser', () => {
    const { view } = renderLocked(KeyringCardStatus.Elsewhere, 'store-qwe')

    expect(view.queryByTestId('keyring-unlock')).not.toBeTruthy()
  })
})

describe('keyring card width beside a vault panel', () => {
  test('spreads across its row while a vault panel is open beside it', async () => {
    const view = renderCard(KeyringCardStatus.Unlocked)
    const article = view.getByTestId('keyring-card')
    expect(article.dataset.spread).toBe('false')

    await fireEvent.click(view.getByTestId('keyring-vault-row'))
    await tick()
    expect(article.dataset.spread).toBe('true')

    await fireEvent.click(view.getByTestId('keyring-vault-row'))
    await tick()
    expect(article.dataset.spread).toBe('false')
  })
})

describe('a vault of the unlocked keyring that is not on this browser', () => {
  /** The same card once the vault opened from its provider. */
  function openCard(): KeyringCardView {
    return {
      ...card(KeyringCardStatus.Unlocked),
      vaults: [
        {
          storeId: 'store-qwe',
          label: 'Travel',
          state: KeyringVaultRowState.Open,
        },
      ],
    }
  }

  function renderAway(status: KeyringCardStatus) {
    const vault = VaultStateTestFixture.create()
    const view: KeyringCardView = {
      ...card(status),
      vaults: [
        {
          storeId: 'store-qwe',
          label: 'store-qwe',
          state: KeyringVaultRowState.Unavailable,
        },
      ],
    }
    const props: ComponentProps<typeof KeyringCard> = {
      vault,
      card: view,
      onOpenVault: () => {},
    }
    return { vault, view: render(KeyringCard, props) }
  }

  test('opens from the sync provider as its row is picked and keeps its panel on the keyrings page', async () => {
    const { vault, view } = renderAway(KeyringCardStatus.Unlocked)
    const openVault = vi
      .spyOn(vault.keyringControl, 'openVault')
      .mockResolvedValue(ok(KeyringActionOutcome.Completed))
    const openSection = vi.spyOn(vault, 'openSection').mockReturnValue()

    await fireEvent.click(view.getByTestId('keyring-vault-row'))
    await tick()

    expect(openVault).toHaveBeenCalledExactlyOnceWith('store-qwe')
    expect(openSection).toHaveBeenCalledExactlyOnceWith(
      WorkspaceSection.Keyrings,
    )
    expect(vault.vaultPanelStoreId).toBe('store-qwe')
    // No panel for it until it is open: no Open step from the provider.
    expect(view.queryByTestId('vault-panel-beside')).not.toBeTruthy()

    await view.rerender({ card: openCard() })
    expect(view.getByTestId('vault-panel-beside')).toBeTruthy()
    expect(view.getByTestId('vault-panel-open')).toBeTruthy()
  })

  test('a failed open says why', async () => {
    const { vault, view } = renderAway(KeyringCardStatus.Unlocked)
    vi.spyOn(vault.keyringControl, 'openVault').mockResolvedValue(
      err(new NativeVaultStorageFailure(new Error('provider unavailable'))),
    )
    vi.spyOn(vault, 'openSection').mockReturnValue()

    await fireEvent.click(view.getByTestId('keyring-vault-row'))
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
      card: card(KeyringCardStatus.Unlocked),
      health: assess_keyring_health(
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

  /** The checklist never opens by itself: only its row on the card does. */
  async function openGuide(view: {
    readonly getByTestId: (testId: string) => HTMLElement
  }): Promise<HTMLElement> {
    const toggle = view.getByTestId('keyring-protection-toggle')
    await fireEvent.click(toggle)
    expect(toggle.getAttribute('aria-expanded')).toBe('true')
    return toggle
  }

  test('the checklist stays one closed row until the person opens it', async () => {
    const props = guide()
    const view = render(KeyringCard, props)
    const toggle = view.getByTestId('keyring-protection-toggle')
    expect(toggle.getAttribute('aria-expanded')).toBe('false')
    expect(view.queryByTestId('keyring-card-protection')).toBeFalsy()
    expect(view.getByTestId('keyring-card').dataset.spread).toBe('false')

    await fireEvent.click(toggle)
    expect(toggle.getAttribute('aria-expanded')).toBe('true')
    expect(view.getByTestId('keyring-card-protection')).toBe(
      document.activeElement,
    )
    await fireEvent.click(toggle)
    expect(toggle.getAttribute('aria-expanded')).toBe('false')
    expect(view.queryByTestId('keyring-card-protection')).toBeFalsy()
  })

  test('landing on a new vault leads with its panel and keeps the checklist one closed row', async () => {
    const base = guide()
    const props: Props = {
      ...base,
      card: {
        ...base.card,
        vaults: [
          {
            storeId: 'store-qwe',
            label: 'qwe',
            state: KeyringVaultRowState.Open,
          },
        ],
      },
    }
    props.vault.vaultPanelStoreId = 'store-qwe'
    const view = render(KeyringCard, props)
    expect(view.getByTestId('keyring-card-vault')).toBeTruthy()
    expect(view.getByTestId('vault-panel-open')).toBeTruthy()
    expect(view.queryByTestId('keyring-card-protection')).toBeFalsy()
    const toggles = view.getAllByTestId('keyring-protection-toggle')
    expect(toggles).toHaveLength(1)
    expect(toggles[0]?.getAttribute('aria-expanded')).toBe('false')
    const details = view.getByTestId('vault-panel-details')
    expect(details.hasAttribute('open')).toBe(false)
    expect(details.textContent).toContain('store-qwe')
    await fireEvent.click(view.getByTestId('vault-panel-close'))
    await tick()
    expect(view.getByTestId('keyring-vault-row')).toBe(document.activeElement)
  })

  test('an opened checklist lasts through a health refresh and closes on the next unlock', async () => {
    const props = guide()
    const view = render(KeyringCard, props)
    const toggle = await openGuide(view)
    const refreshed: Props = { ...guide(), vault: props.vault }
    await view.rerender(refreshed)
    expect(toggle.getAttribute('aria-expanded')).toBe('true')
    await fireEvent.click(view.getByTestId('keyring-protection-close'))
    await tick()
    expect(document.activeElement).toBe(toggle)
    expect(toggle.getAttribute('aria-expanded')).toBe('false')

    await openGuide(view)
    const locked: Props = { ...props, card: card(KeyringCardStatus.Locked) }
    await view.rerender(locked)
    expect(view.queryByTestId('keyring-protection-toggle')).toBeFalsy()
    await view.rerender(props)
    expect(
      view
        .getByTestId('keyring-protection-toggle')
        .getAttribute('aria-expanded'),
    ).toBe('false')
    expect(view.queryByTestId('keyring-card-protection')).toBeFalsy()
  })

  test('a complete keyring has no guide or toggle', () => {
    const props: Props = {
      ...guide(),
      health: assess_keyring_health(
        1,
        1,
        2,
        3,
        NookBrowserExtensionInstallation.Installed,
        NookBrowserExtensionMembership.Joined,
      ),
    }
    expect(props.health.isComplete).toBe(true)
    const view = render(KeyringCard, props)
    expect(view.queryByTestId('keyring-protection-toggle')).toBeFalsy()
    expect(view.queryByTestId('keyring-card-protection')).toBeFalsy()
  })

  test('the setup row counts finished steps and promises autologin when the extension is offered', () => {
    const props: Props = {
      ...guide(),
      health: assess_keyring_health(
        1,
        1,
        2,
        3,
        NookBrowserExtensionInstallation.Installed,
        NookBrowserExtensionMembership.NotJoined,
      ),
    }
    const view = render(KeyringCard, props)
    const toggle = view.getByTestId('keyring-protection-toggle')
    expect(toggle.textContent).toContain(
      props.vault.t(I18N_KEYS.IdentityProtectionRowTitle),
    )
    const detail = view.getByTestId('keyring-protection-row-detail')
    expect(detail.textContent).toContain(
      props.vault.t({
        key: I18N_KEYS.IdentityProtectionRowProgress,
        replacements: { done: '2', total: '3' },
      }),
    )
    expect(detail.textContent).toContain(
      props.vault.t(I18N_KEYS.IdentityProtectionRowBenefitExtension),
    )
    expect(detail.textContent).not.toContain(
      props.vault.t(I18N_KEYS.IdentityProtectionRowBenefit),
    )
  })

  test('without the extension the setup row promises access on every device, not autologin', () => {
    const props = guide()
    const view = render(KeyringCard, props)
    expect(view.getByTestId('keyring-protection-toggle').textContent).toContain(
      props.vault.t(I18N_KEYS.IdentityProtectionRowTitle),
    )
    const detail = view.getByTestId('keyring-protection-row-detail')
    expect(detail.textContent).toContain(
      props.vault.t({
        key: I18N_KEYS.IdentityProtectionRowProgress,
        replacements: { done: '0', total: '2' },
      }),
    )
    expect(detail.textContent).toContain(
      props.vault.t(I18N_KEYS.IdentityProtectionRowBenefit),
    )
    expect(detail.textContent).not.toContain(
      props.vault.t(I18N_KEYS.IdentityProtectionRowBenefitExtension),
    )
  })

  test('a vault panel takes priority, while another keyring’s stale selection does not', async () => {
    const props = guide()
    const view = render(KeyringCard, props)
    await openGuide(view)
    props.vault.vaultPanelStoreId = 'store-qwe'
    await tick()
    expect(view.queryByTestId('keyring-card-protection')).toBeFalsy()
    expect(view.getByTestId('keyring-card-vault')).toBeTruthy()
    props.vault.vaultPanelStoreId = 'store-other'
    await tick()
    expect(view.getByTestId('keyring-card-protection')).toBeTruthy()
  })

  test('a vault temporarily covering the guide clears its import chooser', async () => {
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
            state: KeyringVaultRowState.Available,
          },
        ],
      },
    }
    const view = render(KeyringCard, props)
    const toggle = await openGuide(view)
    const importAction = view.getByTestId('keyring-protection-import')
    await fireEvent.click(importAction)
    await tick()
    expect(importAction.getAttribute('aria-expanded')).toBe('true')
    expect(importAction.getAttribute('aria-controls')).toBe(
      document.activeElement?.id,
    )
    await fireEvent.click(importAction)
    expect(importAction.getAttribute('aria-expanded')).toBe('false')
    expect(view.queryAllByTestId('keyring-import-target')).toHaveLength(0)
    await fireEvent.click(importAction)
    expect(view.queryAllByTestId('keyring-import-target')).toHaveLength(2)

    props.vault.vaultPanelStoreId = 'store-qwe'
    await tick()
    expect(toggle.getAttribute('aria-expanded')).toBe('false')
    expect(view.queryAllByTestId('keyring-import-target')).toHaveLength(0)
    expect(view.getByTestId('keyring-card-vault')).toBeTruthy()

    await fireEvent.click(view.getByTestId('vault-panel-close'))
    expect(toggle.getAttribute('aria-expanded')).toBe('true')
    expect(
      view
        .getByTestId('keyring-protection-import')
        .getAttribute('aria-expanded'),
    ).toBe('false')
    expect(view.queryAllByTestId('keyring-import-target')).toHaveLength(0)
    expect(props.onManageVault).not.toHaveBeenCalled()
  })

  test('a pending overview suppresses guidance without leaving an empty panel', async () => {
    const props = guide()
    const view = render(KeyringCard, props)
    const cardView = view.getByTestId('keyring-card')
    const toggle = await openGuide(view)
    expect(cardView.dataset.spread).toBe('true')
    const opening: Partial<ComponentProps<typeof KeyringCard>> = {
      overviewOpen: true,
    }
    await view.rerender(opening)
    expect(cardView.dataset.spread).toBe('false')
    expect(toggle.getAttribute('aria-expanded')).toBe('false')
    expect(view.queryAllByTestId('keyring-card-protection')).toHaveLength(0)
    const closed: Partial<ComponentProps<typeof KeyringCard>> = {
      overviewOpen: false,
    }
    await view.rerender(closed)
    expect(cardView.dataset.spread).toBe('true')
    expect(toggle.getAttribute('aria-expanded')).toBe('true')
    expect(view.getByTestId('keyring-card-protection')).toBeTruthy()
  })

  test('a checklist action that stays on the dashboard keeps the guide visible', async () => {
    const props = guide()
    const view = render(KeyringCard, props)
    await openGuide(view)
    await fireEvent.click(view.getByTestId('keyring-protection-action'))
    expect(props.onProtect).toHaveBeenCalledOnce()
    expect(view.getByTestId('keyring-card-protection')).toBeTruthy()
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
            state: KeyringVaultRowState.Open,
          },
        ],
      },
    }
    const view = render(KeyringCard, props)
    await openGuide(view)
    const button = view.getByRole('button', { description: /Work/ })
    await fireEvent.click(button)
    expect(props.onManageVault).toHaveBeenCalledExactlyOnceWith({
      keyringId: props.card.keyringId,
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
            state: KeyringVaultRowState.Available,
          },
        ],
      },
    }
    const view = render(KeyringCard, props)
    await openGuide(view)
    const button = view.getByTestId('keyring-protection-import')
    expect(button.getAttribute('aria-expanded')).toBe('false')
    await fireEvent.click(button)
    expect(button.getAttribute('aria-expanded')).toBe('true')
    expect(props.onManageVault).not.toHaveBeenCalled()
    const target = view.getByRole('button', { name: /qwe · store-two/ })
    await fireEvent.click(target)
    expect(props.onManageVault).toHaveBeenCalledExactlyOnceWith({
      keyringId: props.card.keyringId,
      storeId: 'store-two',
      section: WorkspaceSection.Import,
    })
  })

  test('an open vault in another keyring keeps import offered for this keyring', async () => {
    const base = guide()
    base.vault.isAuthenticated = true
    const props: Props = {
      ...base,
      card: {
        ...base.card,
        vaults: [
          {
            storeId: 'store-here',
            label: 'Home',
            state: KeyringVaultRowState.Available,
          },
        ],
      },
    }
    const view = render(KeyringCard, props)
    await openGuide(view)
    await fireEvent.click(view.getByTestId('keyring-protection-import'))
    expect(props.onManageVault).toHaveBeenCalledExactlyOnceWith({
      keyringId: props.card.keyringId,
      storeId: 'store-here',
      section: WorkspaceSection.Import,
    })
  })

  test('an unlocked keyring offers import into a vault that is only in its cloud', async () => {
    const base = guide()
    const props: Props = {
      ...base,
      card: {
        ...base.card,
        vaults: [
          {
            storeId: 'store-cloud',
            label: 'Cloud',
            state: KeyringVaultRowState.Unavailable,
          },
        ],
      },
    }
    const view = render(KeyringCard, props)
    await openGuide(view)
    expect(view.getByTestId('keyring-protection-import').textContent).toContain(
      'Cloud',
    )
  })

  test('without a local vault there is no import destination', async () => {
    const base = guide()
    const props: Props = { ...base, card: { ...base.card, vaults: [] } }
    const view = render(KeyringCard, props)
    await openGuide(view)
    expect(view.getByTestId('keyring-card-protection')).toBeTruthy()
    expect(view.queryByTestId('keyring-protection-import')).toBeFalsy()
  })
})

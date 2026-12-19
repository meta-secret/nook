import { fireEvent, render } from '@testing-library/svelte'
import { Deferred, Effect } from 'effect'
import { tick } from 'svelte'
import { expect, test, vi } from 'vitest'
import {
  assess_keyring_health,
  NookBrowserExtensionInstallation,
  NookBrowserExtensionMembership,
} from '$app-wasm'
import MobileShellChrome from '$lib/components/mobile-shell/MobileShellChrome.svelte'
import {
  MobilePage,
  MobileShell,
  MobileSheet,
  MobileTab,
} from '$lib/components/mobile-shell/mobile-shell.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import { en } from '../../fixtures/locales'

test.each(['Back', 'Escape'])(
  'a completed vault save leaves a subsequent page open after %s',
  async (exit) => {
    const vault = VaultStateTestFixture.create()
    vault.translations = JSON.stringify(en)
    vault.isInitializing = false
    const pending = Effect.runSync(Deferred.make<void>())
    const save = Effect.runPromise(Deferred.await(pending))
    const create = vi
      .spyOn(vault, 'createLocalVaultWithDeviceKeys')
      .mockReturnValue(save)
    const shell = new MobileShell()
    shell.show(MobileSheet.Keyrings)
    const view = render(MobileShellChrome, {
      vault,
      shell,
      place: { tab: MobileTab.Secrets, page: MobilePage.Root },
      health: assess_keyring_health(
        0,
        0,
        1,
        0,
        NookBrowserExtensionInstallation.NotOffered,
        NookBrowserExtensionMembership.NotJoined,
      ),
      keyringName: 'Personal',
      vaultName: 'Work',
      pageTitle: '',
      backLabel: en.common.back,
      listEmpty: true,
      addLabel: '',
      addBlockedReason: '',
      onOpenTab: vi.fn(),
      onBack: vi.fn(),
      onLock: vi.fn(),
      onAddSecret: vi.fn(),
      onImport: vi.fn(),
      onNewKeyring: vi.fn(),
      onJoinKeyring: vi.fn(),
      onManageVaults: vi.fn(),
    })
    await fireEvent.click(view.getByTestId('mobile-switcher-new-vault'))
    await fireEvent.input(view.getByTestId('login-vault-name-input'), {
      target: { value: 'Travel' },
    })
    await fireEvent.click(view.getByTestId('login-create-additional-vault-btn'))
    expect(create).toHaveBeenCalledWith('Travel')
    if (exit === 'Back')
      await fireEvent.click(view.getByTestId('mobile-page-back'))
    else await fireEvent.keyDown(window, { key: 'Escape' })
    const trigger = view.getByTestId('mobile-switcher-new-vault')
    expect(document.activeElement).toBe(trigger)
    if (exit === 'Escape') await fireEvent.click(trigger)
    Effect.runSync(Deferred.succeed(pending, void 0))
    await save
    await tick()
    expect(shell.sheet).toBe(
      exit === 'Back' ? MobileSheet.Keyrings : MobileSheet.NewVault,
    )
  },
)

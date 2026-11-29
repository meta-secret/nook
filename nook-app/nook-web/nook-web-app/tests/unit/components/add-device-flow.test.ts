import { render, screen, within } from '@testing-library/svelte'
import type { ComponentProps } from 'svelte'
import { afterEach, beforeAll, describe, expect, test, vi } from 'vitest'
import { ok } from 'neverthrow'
import initNookWasm, {
  DeviceProtectionStatus,
  type IdentityControlSnapshot,
} from '$app-wasm'
import { type StorageProvider } from '$lib/auth/providers'
import { ProviderRowFixture } from '../provider-fixtures'
import { I18N_KEYS } from '../../../../nook-web-shared/src/generated/i18n-keys'
import {
  IdentityActionOutcome,
  IdentityControlViewKind,
  type IdentityControlView,
} from '$lib/vault/identity-control.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import AddDeviceFlow from '../../../../nook-web-shared/src/vault-app/lib/components/add-device/AddDeviceFlow.svelte'

beforeAll(async () => {
  await initNookWasm()
})

afterEach(() => {
  vi.restoreAllMocks()
})

const IDENTITY = 'Personal'

function cloudMount(): StorageProvider {
  return {
    ...ProviderRowFixture.github(ProviderRowFixture.unscoped('github-1')),
    label: 'GitHub',
  }
}

function snapshot(
  standing: IdentityControlSnapshot['standing'],
): IdentityControlSnapshot {
  return {
    identityId: 'idn_test',
    identityLabel: IDENTITY,
    standing,
    members: [],
    devices: [],
    deviceCount: 0,
    extensionOnThisDevice: 'notJoined',
    joinRequests: [],
    vaults: [],
    mounts: [],
    recoveryPassphrases: [],
  }
}

function renderFlow(standing: IdentityControlSnapshot['standing']) {
  const vault = VaultStateTestFixture.create()
  const ready: IdentityControlView = {
    kind: IdentityControlViewKind.Ready,
    snapshot: snapshot(standing),
  }
  vault.identityControl.view = ready
  vault.identityControl.mounts = [cloudMount()]
  vault.deviceProtectionLockedStatus = DeviceProtectionStatus.Passkey
  vault.openActiveVault('store_vault')
  vi.spyOn(vault.identityControl, 'followOpenVault').mockResolvedValue(
    ok(IdentityActionOutcome.Completed),
  )
  const props = {
    vault,
    identityName: IDENTITY,
    vaultName: 'Work vault',
    onBack: vi.fn(),
    onOpenSync: vi.fn(),
    onManageAccounts: vi.fn(),
  } satisfies ComponentProps<typeof AddDeviceFlow>
  render(AddDeviceFlow, props)
  return vault
}

describe('add a device', () => {
  test('says this browser has not joined instead of showing nothing', () => {
    const vault = renderFlow('pendingJoin')

    const guide = within(screen.getByTestId('setup-guide'))
    expect(guide.getAllByText('Work vault')).toHaveLength(2)
    const steps = guide.getAllByRole('listitem')
    expect(steps.at(2)?.getAttribute('aria-current')).toBe('step')
    expect(screen.getByTestId('add-device-stage').dataset.stage).toBe(
      'not-member',
    )
    expect(screen.getByTestId('add-device-not-member').textContent).toContain(
      vault.t({
        key: I18N_KEYS.AddDeviceNotMemberBrowser,
        replacements: { identity: IDENTITY },
      }),
    )
    expect(screen.queryAllByTestId('onboard-device-submit')).toHaveLength(0)
  })

  test('shows a failure on the page', () => {
    const vault = VaultStateTestFixture.create()
    vault.errorMsg = 'Could not load the identity.'
    vi.spyOn(vault.identityControl, 'followOpenVault').mockResolvedValue(
      ok(IdentityActionOutcome.Completed),
    )
    render(AddDeviceFlow, {
      vault,
      identityName: IDENTITY,
      vaultName: 'Work vault',
      onBack: vi.fn(),
      onOpenSync: vi.fn(),
      onManageAccounts: vi.fn(),
    })

    expect(screen.queryAllByTestId('setup-guide')).toHaveLength(0)
    expect(screen.getByTestId('add-device-back')).toBeTruthy()
    expect(screen.getByTestId('add-device-error').textContent).toContain(
      'Could not load the identity.',
    )
  })
})

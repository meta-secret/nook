import { fireEvent, render, screen } from '@testing-library/svelte'
import type { ComponentProps } from 'svelte'
import { afterEach, beforeAll, describe, expect, test, vi } from 'vitest'
import { ok } from 'neverthrow'
import initNookWasm, {
  NookVaultManager,
  type KeyringControlSnapshot,
  type KeyringJoinRequestView,
} from '$app-wasm'
import { I18N_KEYS } from '../../../../nook-web-shared/src/generated/i18n-keys'
import {
  KeyringActionOutcome,
  KeyringControlViewKind,
  KeyringJoinDecision,
  type KeyringControlView,
  type KeyringJoinAnswer,
} from '$lib/vault/keyring-control.svelte'
import type { VaultState } from '$lib/vault.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import KeyringDevicesPanel from '../../../../nook-web-shared/src/vault-app/lib/components/keyring-control/KeyringDevicesPanel.svelte'

beforeAll(async () => {
  await initNookWasm()
})

afterEach(() => {
  vi.restoreAllMocks()
})

const ASKING_APP = 'app_asking'

function joinRequest(label: string): KeyringJoinRequestView {
  return {
    appId: ASKING_APP,
    label,
    requestedAt: '2026-10-27T09:00:00Z',
  }
}

function keyringWith(requests: KeyringJoinRequestView[]): VaultState {
  const vault = VaultStateTestFixture.create()
  const snapshot: KeyringControlSnapshot = {
    keyringId: 'idn_test',
    keyringLabel: 'Personal',
    standing: 'member',
    members: [
      {
        appId: 'app_here',
        label: '',
        isCurrentInstallation: true,
        onCurrentDevice: true,
        approvedBy: { kind: 'founder' },
      },
    ],
    devices: [],
    deviceCount: 1,
    creation: { state: 'Unavailable' },
    extensionOnThisDevice: 'notJoined',
    joinRequests: requests,
    vaults: [],
    mounts: [],
    recoveryPassphrases: [],
  }
  const ready: KeyringControlView = {
    kind: KeyringControlViewKind.Ready,
    snapshot,
  }
  vault.keyringControl.view = ready
  vi.spyOn(vault.keyringControl, 'followOpenVault').mockResolvedValue(
    ok(KeyringActionOutcome.Completed),
  )
  return vault
}

function renderPanel(vault: VaultState): void {
  const props: ComponentProps<typeof KeyringDevicesPanel> = { vault }
  render(KeyringDevicesPanel, props)
}

describe('devices asking to join the keyring', () => {
  test('the Devices page lists a device asking to join, with its name', () => {
    const vault = keyringWith([joinRequest('Work laptop')])
    renderPanel(vault)

    const row = screen.getByTestId('keyring-join-request')
    expect(row.dataset.appId).toBe(ASKING_APP)
    expect(row.textContent).toContain('Work laptop')
    expect(screen.getByTestId('keyring-join-requests').textContent).toContain(
      vault.t(I18N_KEYS.IdentityControlJoinRequestsTitle),
    )
  })

  test('an unnamed device is listed as an unnamed app', () => {
    const vault = keyringWith([joinRequest('')])
    renderPanel(vault)

    expect(screen.getByTestId('keyring-join-request').textContent).toContain(
      vault.t(I18N_KEYS.IdentityControlUnnamedApp),
    )
  })

  test('nothing is listed when no device asks', () => {
    const vault = keyringWith([])
    renderPanel(vault)

    expect(screen.queryAllByTestId('keyring-join-requests')).toHaveLength(0)
  })

  test('approve and deny answer that device', async () => {
    const vault = keyringWith([joinRequest('Work laptop')])
    const answers: KeyringJoinAnswer[] = []
    vi.spyOn(vault.keyringControl, 'answerJoin').mockImplementation(
      (answer) => {
        answers.push(answer)
        return Promise.resolve(ok(KeyringActionOutcome.Completed))
      },
    )
    renderPanel(vault)

    await fireEvent.click(screen.getByTestId('keyring-join-request-approve'))
    await fireEvent.click(screen.getByTestId('keyring-join-request-deny'))

    const expected: KeyringJoinAnswer[] = [
      { appId: ASKING_APP, decision: KeyringJoinDecision.Approve },
      { appId: ASKING_APP, decision: KeyringJoinDecision.Deny },
    ]
    expect(answers).toEqual(expected)
  })

  test('an answer goes to Rust and then reaches every mount', async () => {
    const vault = keyringWith([joinRequest('Work laptop')])
    const manager = new NookVaultManager()
    const approved: string[] = []
    const denied: string[] = []
    vi.spyOn(manager, 'approve_keyring_join').mockImplementation((appId) => {
      approved.push(appId)
      return Promise.resolve()
    })
    vi.spyOn(manager, 'deny_keyring_join').mockImplementation((appId) => {
      denied.push(appId)
      return Promise.resolve()
    })
    vi.spyOn(vault, 'admitManager').mockReturnValue(ok(manager))
    VaultStateTestFixture.runStorageImmediately(vault)
    const synced = vi
      .spyOn(vault.keyringControl, 'syncWithMounts')
      .mockResolvedValue(ok(KeyringActionOutcome.Completed))

    const approve: KeyringJoinAnswer = {
      appId: ASKING_APP,
      decision: KeyringJoinDecision.Approve,
    }
    const deny: KeyringJoinAnswer = {
      appId: ASKING_APP,
      decision: KeyringJoinDecision.Deny,
    }
    expect((await vault.keyringControl.answerJoin(approve)).isOk()).toBe(true)
    expect(vault.successMsg).toBe(
      vault.t(I18N_KEYS.IdentityControlJoinRequestApproved),
    )
    expect((await vault.keyringControl.answerJoin(deny)).isOk()).toBe(true)

    expect(approved).toEqual([ASKING_APP])
    expect(denied).toEqual([ASKING_APP])
    expect(synced).toHaveBeenCalledTimes(2)
  })
})

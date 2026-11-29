import { render } from '@testing-library/svelte'
import type { ComponentProps } from 'svelte'
import { describe, expect, test, vi } from 'vitest'
import type { VaultState } from '$lib/vault.svelte'
import { FirstRunStage } from '$lib/vault/state/ui.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import VaultAccessGate from '../../../../nook-web-shared/src/vault-app/lib/components/app/VaultAccessGate.svelte'

function gate(vault: VaultState, showAccessGate: boolean) {
  const props = {
    vault,
    showAccessGate,
    existingVaultNeedsDeviceUnlock: false,
    showPasskeyOverlay: false,
    sentinelInvitationRequest: '',
    sentinelParticipantResponsePending: false,
    sentinelParticipantResponse: '',
    sentinelOnboardingPackage: '',
    onUnlock: vi.fn(async () => {}),
    onUnlockOnCard: vi.fn(async () => {}),
    onUseEnrollmentCode: vi.fn(async () => {}),
    onAcceptSentinelOnboardingPackage: vi.fn(async () => {}),
    onSentinelUnlocked: vi.fn(async () => {}),
    onCreateDeviceVault: vi.fn(async () => {}),
    onStartSentinelGenesis: vi.fn(async () => false),
    onCreateSentinelParticipantKey: vi.fn(async () => {
      throw new Error('Not used in startup failure presentation')
    }),
    onCreateSentinelParticipantResponse: vi.fn(async () => {
      throw new Error('Not used in startup failure presentation')
    }),
    onDismissPasskey: vi.fn(),
  } satisfies ComponentProps<typeof VaultAccessGate>
  return render(VaultAccessGate, props)
}

describe('vault access gate', () => {
  test('keeps the first vault form while an unlocked manager is still saving it', () => {
    const vault = VaultStateTestFixture.create()
    vault.firstRun = FirstRunStage.Vault
    vault.isAuthenticated = true
    vault.isVerifying = true
    const view = gate(vault, true)

    expect(view.queryByTestId('first-run-vault-step')).toBeTruthy()
    expect(
      view
        .getByTestId('login-create-device-vault-btn')
        .hasAttribute('disabled'),
    ).toBe(true)
  })

  test('shows a startup failure before provider loading makes login available', () => {
    const vault = VaultStateTestFixture.create()
    vault.errorMsg = 'Provider startup failed'
    vi.spyOn(vault, 't').mockImplementation((request) =>
      typeof request === 'string' ? request : request.key,
    )
    const view = gate(vault, false)

    expect(view.getByTestId('vault-error').textContent).toContain(
      'Provider startup failed',
    )
    expect(view.queryAllByTestId('login-gate')).toHaveLength(0)
  })
})

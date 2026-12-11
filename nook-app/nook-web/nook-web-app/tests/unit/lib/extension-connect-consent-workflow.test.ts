import { err, ok } from 'neverthrow'
import { ExtensionConnectFollowKind } from '$web-shared/extension/extension-connect-progress'
import { beforeEach, describe, expect, test, vi } from 'vitest'

const approvalPort = vi.hoisted(() => ({
  authorize: vi.fn(),
  prepareAuthorizedGrant: vi.fn(),
  deliver: vi.fn(),
  admitCompletion: vi.fn(),
  releaseAuthorization: vi.fn(),
}))

vi.mock('$lib/extension/keyring-approval', () => ({
  ExtensionKeyringApproval: vi.fn(
    function ExtensionKeyringApprovalTestDouble() {
      return approvalPort
    },
  ),
}))

import {
  ExtensionConsentDeliveryOutcomeKind,
  ExtensionConsentRejectionKind,
  ExtensionConsentWorkflowFailureKind,
  ExtensionConsentWorkflowKind,
  ExtensionConsentWorkflowNoticeKind,
  ExtensionConnectConsentWorkflow,
  ExtensionConsentWorkflowPresentation,
  type ExtensionConsentApprovalRequest,
  type ExtensionConsentNoticeRequest,
  type ExtensionConsentWorkflowState,
} from '$lib/components/extension-connect-consent-workflow'
import { ExtensionConsentCloseOutcome } from '$lib/components/extension-connect-consent-outcome'
import {
  ExtensionConnectScope,
  type ExtensionConnectRequest,
} from '$lib/extension/connect'
import {
  ExtensionPairingDeliveryKind,
  ExtensionPairingRejectionReason,
} from '$lib/extension/extension-pairing-delivery'
import { I18N_KEYS } from '../../../../nook-web-shared/src/generated/i18n-keys'
import { ExtensionKeyringApproval } from '$lib/extension/keyring-approval'
import type { ExtensionKeyringMember } from '$lib/extension/keyring-membership'
import {
  NativeVaultStorageFailure,
  VaultStorageFailure,
  VaultStorageFailureKind,
} from '$lib/runtime/storage-failure'
import {
  DeviceProtectionStatus,
  NookExtensionConsentApprovalAvailabilityState,
  NookExtensionConsentPhaseState,
  NookExtensionConsentVaultReadiness,
  NookVaultManager,
} from '$app-wasm'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import type { VaultState } from '$lib/vault.svelte'
import type { ExtensionPairingApprovedMessage } from '$web-shared/extension/runtime-messages'
import { ExtensionPairingApprovedMessageType } from '$web-shared/extension/runtime-messages'
import type { NookExtensionConsentPhase } from '$app-wasm'
import { IdentityActionOutcome } from '$lib/vault/identity-control.svelte'

type ExtensionConsentWorkflowFixtureConstruction = {
  readonly vault: VaultState
  readonly request: ExtensionConnectRequest
}

const member: ExtensionKeyringMember = { identityId: 'identity-1' }

const approvedMessage = {
  type: ExtensionPairingApprovedMessageType.NookExtensionPairingApproved,
  payload: {
    deviceId: 'device-1',
    devicePublicKey: 'device-key',
    deviceSigningPublicKey: 'signing-key',
    deviceLabel: 'Nook Extension',
    approvedAt: 1,
    scopes: [ExtensionConnectScope.VaultAccess],
    identityId: 'identity-1',
    identityLabel: 'Personal',
    identityEvents: ['identity-event-1'],
    vaults: [],
    providers: { apps: [] },
  },
} satisfies ExtensionPairingApprovedMessage

/** The keyring unlocked on this browser, with no vault open. */
function createHarness() {
  const vault = VaultStateTestFixture.create()
  vault.openManager(new NookVaultManager())
  vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
  // After delivery the keyring lists the extension among its apps.
  const loadSnapshot = vi
    .spyOn(vault.identityControl, 'loadSnapshot')
    .mockResolvedValue(ok(IdentityActionOutcome.Completed))
  const request: ExtensionConnectRequest = {
    follow: { kind: ExtensionConnectFollowKind.Unnamed },
    deviceId: 'device-1',
    devicePublicKey: 'device-key',
    deviceSigningPublicKey: 'signing-key',
    extensionRuntimeId: 'extension-1',
    deviceLabel: 'Nook Extension',
    scopes: [ExtensionConnectScope.VaultAccess],
  }
  const workflowConstruction: ExtensionConsentWorkflowFixtureConstruction = {
    vault,
    request,
  }
  const workflow = new ExtensionConnectConsentWorkflow(workflowConstruction)
  return { vault, workflow, request, loadSnapshot }
}

class DeferredWorkflowStage<T> {
  private complete: (value: T) => void = () => {
    throw new Error('Deferred value was not initialized.')
  }

  readonly promise: Promise<T>

  constructor() {
    this.promise = new Promise<T>((resolve) => {
      this.complete = resolve
    })
  }

  resume(value: T): void {
    this.complete(value)
  }
}

async function approve(harness: ReturnType<typeof createHarness>) {
  let state: ExtensionConsentWorkflowState = harness.workflow.initialState()
  const approvalRequest: ExtensionConsentApprovalRequest = {
    state,
    publish: (next) => {
      state = next
    },
  }
  await harness.workflow.approve(approvalRequest)
  return state
}

beforeEach(() => {
  vi.restoreAllMocks()
  vi.clearAllMocks()
  approvalPort.authorize.mockResolvedValue(ok(member))
  approvalPort.prepareAuthorizedGrant.mockResolvedValue(ok(approvedMessage))
  approvalPort.deliver.mockResolvedValue(
    ok({ kind: ExtensionPairingDeliveryKind.Delivered, eventCount: 1 }),
  )
  approvalPort.admitCompletion.mockReturnValue(ok())
  approvalPort.releaseAuthorization.mockImplementation(() => {})
})

describe('extension consent web workflow', () => {
  test('maps each semantic readiness fact into a Rust observation', () => {
    const scenarios: ReadonlyArray<{
      readonly readiness: NookExtensionConsentVaultReadiness
      readonly availability: NookExtensionConsentApprovalAvailabilityState
      readonly arrange: (vault: VaultState) => void
    }> = [
      {
        readiness: NookExtensionConsentVaultReadiness.ManagerUnavailable,
        availability:
          NookExtensionConsentApprovalAvailabilityState.ManagerUnavailable,
        arrange: (vault) => vault.clearManager(),
      },
      {
        readiness: NookExtensionConsentVaultReadiness.Locked,
        availability: NookExtensionConsentApprovalAvailabilityState.VaultLocked,
        arrange: (vault) =>
          (vault.deviceProtectionStatus = DeviceProtectionStatus.Passkey),
      },
      {
        readiness: NookExtensionConsentVaultReadiness.Verifying,
        availability: NookExtensionConsentApprovalAvailabilityState.VaultBusy,
        arrange: (vault) => (vault.isVerifying = true),
      },
      {
        readiness: NookExtensionConsentVaultReadiness.Saving,
        availability: NookExtensionConsentApprovalAvailabilityState.VaultBusy,
        arrange: (vault) => (vault.isSaving = true),
      },
      {
        readiness: NookExtensionConsentVaultReadiness.Ready,
        availability: NookExtensionConsentApprovalAvailabilityState.Available,
        arrange: () => {},
      },
    ]
    for (const scenario of scenarios) {
      const harness = createHarness()
      scenario.arrange(harness.vault)

      const state = harness.workflow.initialState()
      expect(harness.workflow.approvalAvailability(state)).toBe(
        scenario.availability,
      )
      expect(state.phase.state).toBe(
        NookExtensionConsentPhaseState.AwaitingAuthorization,
      )
      harness.workflow.dispose()
    }
  })

  test('defers eligibility to Rust and does not authorize while blocked', async () => {
    const harness = createHarness()
    harness.vault.isSaving = true

    const initial = harness.workflow.initialState()
    const publish = vi.fn<(state: ExtensionConsentWorkflowState) => void>()
    const approvalRequest: ExtensionConsentApprovalRequest = {
      state: initial,
      publish,
    }
    await harness.workflow.approve(approvalRequest)

    expect(approvalPort.authorize).not.toHaveBeenCalled()
    harness.workflow.dispose()
  })

  test('approves into the unlocked keyring with no vault open', async () => {
    const harness = createHarness()
    expect(harness.vault.isAuthenticated).toBe(false)
    expect(harness.vault.hasActiveVaultStore).toBe(false)
    const initial = harness.workflow.initialState()
    expect(harness.workflow.approvalAvailability(initial)).toBe(
      NookExtensionConsentApprovalAvailabilityState.Available,
    )
    expect(harness.workflow.canAuthorize(initial)).toBe(true)

    let state: ExtensionConsentWorkflowState = initial
    const approvalRequest: ExtensionConsentApprovalRequest = {
      state,
      publish: (next) => {
        state = next
      },
    }
    await harness.workflow.approve(approvalRequest)

    expect(state.kind).toBe(ExtensionConsentWorkflowKind.Completed)
    expect(ExtensionKeyringApproval).toHaveBeenCalledWith(
      harness.vault,
      harness.request,
    )
    expect(approvalPort.authorize).toHaveBeenCalledOnce()
    expect(harness.loadSnapshot).toHaveBeenCalledOnce()
    harness.workflow.dispose()
  })

  test('a locked keyring asks to be unlocked and approves nothing', async () => {
    const harness = createHarness()
    harness.vault.deviceProtectionStatus = DeviceProtectionStatus.Passkey
    const initial = harness.workflow.initialState()
    const availability = harness.workflow.approvalAvailability(initial)
    const noticeRequest: ExtensionConsentNoticeRequest = {
      state: initial,
      availability,
    }

    expect(availability).toBe(
      NookExtensionConsentApprovalAvailabilityState.VaultLocked,
    )
    expect(
      new ExtensionConsentWorkflowPresentation().notice(noticeRequest),
    ).toEqual({
      kind: ExtensionConsentWorkflowNoticeKind.Message,
      translationKey: I18N_KEYS.ExtensionConsentUnlockFirst,
    })
    expect(harness.workflow.canAuthorize(initial)).toBe(false)
    const publish = vi.fn<(state: ExtensionConsentWorkflowState) => void>()
    const approvalRequest: ExtensionConsentApprovalRequest = {
      state: initial,
      publish,
    }
    await harness.workflow.approve(approvalRequest)

    expect(ExtensionKeyringApproval).not.toHaveBeenCalled()
    expect(approvalPort.authorize).not.toHaveBeenCalled()
    expect(publish).not.toHaveBeenCalled()
    harness.workflow.dispose()
  })

  test('a keyring that changed during the approval reports the approval failed', async () => {
    const harness = createHarness()
    approvalPort.prepareAuthorizedGrant.mockResolvedValue(
      err(
        new VaultStorageFailure(
          VaultStorageFailureKind.ExtensionApprovalContextChanged,
        ),
      ),
    )

    const state = await approve(harness)
    const noticeRequest: ExtensionConsentNoticeRequest = {
      state,
      availability: harness.workflow.approvalAvailability(state),
    }

    expect(state.kind).toBe(ExtensionConsentWorkflowKind.Failed)
    if (state.kind !== ExtensionConsentWorkflowKind.Failed)
      expect.fail('the changed keyring must fail the approval')
    expect(state.failure.kind).toBe(
      ExtensionConsentWorkflowFailureKind.GrantPreparation,
    )
    expect(
      new ExtensionConsentWorkflowPresentation().notice(noticeRequest),
    ).toEqual({
      kind: ExtensionConsentWorkflowNoticeKind.Message,
      translationKey: I18N_KEYS.ExtensionConsentApprovalFailed,
    })
    expect(approvalPort.deliver).not.toHaveBeenCalled()
    expect(harness.loadSnapshot).not.toHaveBeenCalled()
    harness.workflow.dispose()
  })

  test('transitions durable approval before grant delivery and completes delivered outcome', async () => {
    const harness = createHarness()

    const state = await approve(harness)

    expect(state.kind).toBe(ExtensionConsentWorkflowKind.Completed)
    if (state.kind !== ExtensionConsentWorkflowKind.Completed)
      expect.fail('approval must complete')
    expect(state.phase.state).toBe(NookExtensionConsentPhaseState.Approved)
    expect(state.outcome).toEqual({
      kind: ExtensionConsentDeliveryOutcomeKind.Delivered,
      eventCount: 1,
    })
    expect(harness.workflow.closeOutcome(state)).toBe(
      ExtensionConsentCloseOutcome.Approved,
    )
    harness.workflow.dispose()
  })

  test.each([
    {
      name: 'messaging unavailable',
      delivery: { kind: ExtensionPairingDeliveryKind.MessagingUnavailable },
      outcome: {
        kind: ExtensionConsentDeliveryOutcomeKind.MessagingUnavailable,
      },
      notice: {
        kind: ExtensionConsentWorkflowNoticeKind.Message,
        translationKey: I18N_KEYS.ExtensionConsentMessagingUnavailable,
      },
    },
    {
      name: 'rejected with its typed reason',
      delivery: {
        kind: ExtensionPairingDeliveryKind.Rejected,
        reason: ExtensionPairingRejectionReason.EventLogAccessNotGranted,
      },
      outcome: {
        kind: ExtensionConsentDeliveryOutcomeKind.Rejected,
        rejection: {
          kind: ExtensionConsentRejectionKind.WithReason,
          reason: ExtensionPairingRejectionReason.EventLogAccessNotGranted,
        },
      },
      notice: {
        kind: ExtensionConsentWorkflowNoticeKind.Rejected,
        translationKey: I18N_KEYS.ExtensionConsentGrantRejected,
        rejection: {
          kind: ExtensionConsentRejectionKind.WithReason,
          reason: ExtensionPairingRejectionReason.EventLogAccessNotGranted,
        },
      },
    },
  ])(
    'keeps $name retryable after Rust approval',
    async ({ delivery, outcome, notice: expectedNotice }) => {
      const harness = createHarness()
      const refreshKeyring = harness.loadSnapshot
      approvalPort.deliver.mockResolvedValueOnce(ok(delivery))

      const retryableState = await approve(harness)
      const noticeRequest: ExtensionConsentNoticeRequest = {
        state: retryableState,
        availability: harness.workflow.approvalAvailability(retryableState),
      }
      const notice = new ExtensionConsentWorkflowPresentation().notice(
        noticeRequest,
      )

      expect(retryableState.kind).toBe(ExtensionConsentWorkflowKind.Failed)
      if (retryableState.kind === ExtensionConsentWorkflowKind.Failed) {
        expect(retryableState.phase.state).toBe(
          NookExtensionConsentPhaseState.Approved,
        )
        expect(retryableState.failure.kind).toBe(
          ExtensionConsentWorkflowFailureKind.NonDeliveryOutcome,
        )
        if (
          retryableState.failure.kind ===
          ExtensionConsentWorkflowFailureKind.NonDeliveryOutcome
        ) {
          expect(retryableState.failure.outcome).toEqual(outcome)
        }
      }
      expect(harness.workflow.canContinue(retryableState)).toBe(true)
      expect(
        new ExtensionConsentWorkflowPresentation().actionTranslationKey(
          retryableState,
        ),
      ).toBe(I18N_KEYS.DevicesAccessTryAgain)
      expect(harness.workflow.closeOutcome(retryableState)).toBe(
        ExtensionConsentCloseOutcome.Approved,
      )
      expect(notice).toEqual(expectedNotice)
      expect(approvalPort.authorize).toHaveBeenCalledTimes(1)
      expect(refreshKeyring).not.toHaveBeenCalled()
      expect(approvalPort.admitCompletion).not.toHaveBeenCalled()

      let state = retryableState
      const retryApprovalRequest: ExtensionConsentApprovalRequest = {
        state,
        publish: (next) => {
          state = next
        },
      }
      await harness.workflow.approve(retryApprovalRequest)

      expect(state.kind).toBe(ExtensionConsentWorkflowKind.Completed)
      if (state.kind === ExtensionConsentWorkflowKind.Completed) {
        expect(state.outcome.kind).toBe(
          ExtensionConsentDeliveryOutcomeKind.Delivered,
        )
      }
      expect(approvalPort.authorize).toHaveBeenCalledTimes(1)
      expect(approvalPort.prepareAuthorizedGrant).toHaveBeenCalledTimes(2)
      expect(approvalPort.deliver).toHaveBeenCalledTimes(2)
      expect(refreshKeyring).toHaveBeenCalledTimes(1)
      expect(approvalPort.admitCompletion).toHaveBeenCalledTimes(1)
      harness.workflow.dispose()
    },
  )

  test('preserves rejection without inventing a free-form reason', async () => {
    const harness = createHarness()
    approvalPort.deliver.mockResolvedValue(
      ok({ kind: ExtensionPairingDeliveryKind.Rejected }),
    )

    const state = await approve(harness)

    expect(state.kind).toBe(ExtensionConsentWorkflowKind.Failed)
    if (state.kind !== ExtensionConsentWorkflowKind.Failed)
      expect.fail('authorization must fail')
    if (state.kind === ExtensionConsentWorkflowKind.Failed) {
      expect(state.failure.kind).toBe(
        ExtensionConsentWorkflowFailureKind.NonDeliveryOutcome,
      )
      if (
        state.failure.kind ===
        ExtensionConsentWorkflowFailureKind.NonDeliveryOutcome
      ) {
        expect(state.failure.outcome).toEqual({
          kind: ExtensionConsentDeliveryOutcomeKind.Rejected,
          rejection: { kind: ExtensionConsentRejectionKind.WithoutReason },
        })
      }
    }
    harness.workflow.dispose()
  })

  test('keeps authorization failure retryable and cancellation-owned', async () => {
    const harness = createHarness()
    const failure = new NativeVaultStorageFailure(
      new Error('provider unavailable'),
    )
    approvalPort.authorize.mockResolvedValue(err(failure))

    const state = await approve(harness)
    const noticeRequest: ExtensionConsentNoticeRequest = {
      state,
      availability: harness.workflow.approvalAvailability(state),
    }
    const notice = new ExtensionConsentWorkflowPresentation().notice(
      noticeRequest,
    )

    expect(state.kind).toBe(ExtensionConsentWorkflowKind.Failed)
    if (state.kind !== ExtensionConsentWorkflowKind.Failed)
      expect.fail('grant preparation must fail')
    expect(state.phase.state).toBe(
      NookExtensionConsentPhaseState.AuthorizationFailed,
    )
    expect(state.failure.kind).toBe(
      ExtensionConsentWorkflowFailureKind.Authorization,
    )
    expect(notice).toEqual({
      kind: ExtensionConsentWorkflowNoticeKind.Message,
      translationKey: failure.translationKey,
    })
    expect(harness.workflow.closeOutcome(state)).toBe(
      ExtensionConsentCloseOutcome.Cancelled,
    )
    expect(harness.workflow.approvalAvailability(state)).toBe(
      NookExtensionConsentApprovalAvailabilityState.RetryAvailable,
    )
    harness.workflow.dispose()
  })

  test('retains approved phase after grant preparation failure', async () => {
    const harness = createHarness()
    const failure = new NativeVaultStorageFailure(
      new Error('provider unavailable'),
    )
    approvalPort.prepareAuthorizedGrant.mockResolvedValue(err(failure))

    const state = await approve(harness)

    expect(state.kind).toBe(ExtensionConsentWorkflowKind.Failed)
    if (state.kind !== ExtensionConsentWorkflowKind.Failed)
      expect.fail('delivery admission must fail')
    expect(state.phase.state).toBe(NookExtensionConsentPhaseState.Approved)
    expect(state.failure.kind).toBe(
      ExtensionConsentWorkflowFailureKind.GrantPreparation,
    )
    expect(harness.workflow.closeOutcome(state)).toBe(
      ExtensionConsentCloseOutcome.Approved,
    )
    harness.workflow.dispose()
  })

  test('retains approved phase after delivery admission failure', async () => {
    const harness = createHarness()
    const failure = new NativeVaultStorageFailure(
      new Error('provider unavailable'),
    )
    approvalPort.deliver.mockResolvedValue(err(failure))

    const state = await approve(harness)

    expect(state.kind).toBe(ExtensionConsentWorkflowKind.Failed)
    if (state.kind !== ExtensionConsentWorkflowKind.Failed)
      expect.fail('browser handoff must fail')
    expect(state.phase.state).toBe(NookExtensionConsentPhaseState.Approved)
    expect(state.failure.kind).toBe(
      ExtensionConsentWorkflowFailureKind.DeliveryAdmission,
    )
    expect(harness.workflow.closeOutcome(state)).toBe(
      ExtensionConsentCloseOutcome.Approved,
    )
    harness.workflow.dispose()
  })

  test('retains approved phase when browser handoff throws', async () => {
    const harness = createHarness()
    approvalPort.deliver.mockRejectedValue(new Error('browser failure'))

    const state = await approve(harness)
    const noticeRequest: ExtensionConsentNoticeRequest = {
      state,
      availability: harness.workflow.approvalAvailability(state),
    }
    const notice = new ExtensionConsentWorkflowPresentation().notice(
      noticeRequest,
    )

    expect(state.kind).toBe(ExtensionConsentWorkflowKind.Failed)
    if (state.kind !== ExtensionConsentWorkflowKind.Failed)
      expect.fail('device refresh must fail')
    expect(state.phase.state).toBe(NookExtensionConsentPhaseState.Approved)
    expect(state.failure.kind).toBe(
      ExtensionConsentWorkflowFailureKind.BrowserHandoff,
    )
    expect(notice).toEqual({
      kind: ExtensionConsentWorkflowNoticeKind.Message,
      translationKey: I18N_KEYS.ExtensionConnectIdentityHandoffFailed,
    })
    harness.workflow.dispose()
  })

  test('retains approved phase for refresh and completion failures', async () => {
    const harness = createHarness()
    const failure = new NativeVaultStorageFailure(
      new Error('provider unavailable'),
    )
    harness.loadSnapshot.mockResolvedValue(err(failure))

    const state = await approve(harness)

    expect(state.kind).toBe(ExtensionConsentWorkflowKind.Failed)
    if (state.kind !== ExtensionConsentWorkflowKind.Failed)
      expect.fail('workflow must fail after device refresh rejection')
    expect(state.phase.state).toBe(NookExtensionConsentPhaseState.Approved)
    expect(state.failure.kind).toBe(
      ExtensionConsentWorkflowFailureKind.DeviceRefresh,
    )

    approvalPort.admitCompletion.mockReturnValue(err(failure))
    const completionHarness = createHarness()
    const completionState = await approve(completionHarness)
    expect(completionState.kind).toBe(ExtensionConsentWorkflowKind.Failed)
    if (completionState.kind !== ExtensionConsentWorkflowKind.Failed)
      expect.fail('completion admission must fail')
    expect(completionState.phase.state).toBe(
      NookExtensionConsentPhaseState.Approved,
    )
    expect(completionState.failure.kind).toBe(
      ExtensionConsentWorkflowFailureKind.CompletionAdmission,
    )
    harness.workflow.dispose()
    completionHarness.workflow.dispose()
  })

  test.each([
    {
      name: 'grant preparation',
      kind: ExtensionConsentWorkflowFailureKind.GrantPreparation,
      deliveryCalls: 1,
      refreshCalls: 1,
      completionCalls: 1,
    },
    {
      name: 'browser handoff',
      kind: ExtensionConsentWorkflowFailureKind.BrowserHandoff,
      deliveryCalls: 2,
      refreshCalls: 1,
      completionCalls: 1,
    },
    {
      name: 'delivery admission',
      kind: ExtensionConsentWorkflowFailureKind.DeliveryAdmission,
      deliveryCalls: 2,
      refreshCalls: 1,
      completionCalls: 1,
    },
    {
      name: 'device refresh',
      kind: ExtensionConsentWorkflowFailureKind.DeviceRefresh,
      deliveryCalls: 2,
      refreshCalls: 2,
      completionCalls: 1,
    },
    {
      name: 'completion admission',
      kind: ExtensionConsentWorkflowFailureKind.CompletionAdmission,
      deliveryCalls: 2,
      refreshCalls: 2,
      completionCalls: 2,
    },
  ])(
    'retries $name using the existing approval',
    async ({ kind, deliveryCalls, refreshCalls, completionCalls }) => {
      const harness = createHarness()
      const failure = new NativeVaultStorageFailure(
        new Error('provider unavailable'),
      )
      const refreshKeyring = harness.loadSnapshot

      switch (kind) {
        case ExtensionConsentWorkflowFailureKind.GrantPreparation:
          approvalPort.prepareAuthorizedGrant.mockResolvedValueOnce(
            err(failure),
          )
          break
        case ExtensionConsentWorkflowFailureKind.BrowserHandoff:
          approvalPort.deliver.mockRejectedValueOnce(
            new Error('browser handoff failed'),
          )
          break
        case ExtensionConsentWorkflowFailureKind.DeliveryAdmission:
          approvalPort.deliver.mockResolvedValueOnce(err(failure))
          break
        case ExtensionConsentWorkflowFailureKind.DeviceRefresh:
          refreshKeyring.mockResolvedValueOnce(err(failure))
          break
        case ExtensionConsentWorkflowFailureKind.CompletionAdmission:
          approvalPort.admitCompletion.mockReturnValueOnce(err(failure))
          break
        case ExtensionConsentWorkflowFailureKind.Authorization:
        case ExtensionConsentWorkflowFailureKind.NonDeliveryOutcome:
        case ExtensionConsentWorkflowFailureKind.ProviderTransition:
          throw new Error('Scenario must fail after durable approval.')
      }

      let state: ExtensionConsentWorkflowState = harness.workflow.initialState()
      const failedApprovalRequest: ExtensionConsentApprovalRequest = {
        state,
        publish: (next) => {
          state = next
        },
      }
      await harness.workflow.approve(failedApprovalRequest)

      expect(state.kind).toBe(ExtensionConsentWorkflowKind.Failed)
      expect(state.phase.state).toBe(NookExtensionConsentPhaseState.Approved)
      if (state.kind === ExtensionConsentWorkflowKind.Failed) {
        expect(state.failure.kind).toBe(kind)
      }
      expect(harness.workflow.approvalAvailability(state)).toBe(
        NookExtensionConsentApprovalAvailabilityState.AlreadyApproved,
      )
      expect(harness.workflow.closeOutcome(state)).toBe(
        ExtensionConsentCloseOutcome.Approved,
      )
      expect(harness.workflow.canContinue(state)).toBe(true)
      expect(
        new ExtensionConsentWorkflowPresentation().actionTranslationKey(state),
      ).toBe(I18N_KEYS.DevicesAccessTryAgain)

      const retryApprovalRequest: ExtensionConsentApprovalRequest = {
        state,
        publish: (next) => {
          state = next
        },
      }
      await harness.workflow.approve(retryApprovalRequest)

      expect(state.kind).toBe(ExtensionConsentWorkflowKind.Completed)
      expect(harness.workflow.canContinue(state)).toBe(false)
      expect(approvalPort.authorize).toHaveBeenCalledTimes(1)
      expect(approvalPort.prepareAuthorizedGrant).toHaveBeenCalledTimes(2)
      expect(approvalPort.deliver).toHaveBeenCalledTimes(deliveryCalls)
      expect(refreshKeyring).toHaveBeenCalledTimes(refreshCalls)
      expect(approvalPort.admitCompletion).toHaveBeenCalledTimes(
        completionCalls,
      )
      harness.workflow.dispose()
    },
  )

  test('defers phase disposal until an in-flight approval stops and suppresses later publication', async () => {
    const harness = createHarness()
    const preparationStarted = new DeferredWorkflowStage<boolean>()
    const releasePreparation = new DeferredWorkflowStage<boolean>()
    approvalPort.prepareAuthorizedGrant.mockImplementationOnce(async () => {
      preparationStarted.resume(true)
      await releasePreparation.promise
      return ok(approvedMessage)
    })

    const trackedPhases = new Set<NookExtensionConsentPhase>()
    const phaseFreeCounts: Array<{ value: number }> = []
    const trackPhase = (phase: NookExtensionConsentPhase) => {
      if (trackedPhases.has(phase)) return
      trackedPhases.add(phase)
      const count = { value: 0 }
      phaseFreeCounts.push(count)
      const free = phase.free.bind(phase)
      vi.spyOn(phase, 'free').mockImplementation(() => {
        count.value += 1
        free()
      })
    }

    let state: ExtensionConsentWorkflowState = harness.workflow.initialState()
    trackPhase(state.phase)
    let publicationCount = 0
    const approvalRequest: ExtensionConsentApprovalRequest = {
      state,
      publish: (next) => {
        publicationCount += 1
        trackPhase(next.phase)
        state = next
      },
    }
    const operation = harness.workflow.approve(approvalRequest)

    await preparationStarted.promise
    expect(state.kind).toBe(ExtensionConsentWorkflowKind.PreparingGrant)
    expect(phaseFreeCounts.map(({ value }) => value)).toEqual([1, 1, 0])
    const publicationsBeforeDispose = publicationCount

    harness.workflow.dispose()

    expect(phaseFreeCounts.map(({ value }) => value)).toEqual([1, 1, 0])
    releasePreparation.resume(true)
    await operation

    expect(publicationCount).toBe(publicationsBeforeDispose)
    expect(approvalPort.deliver).not.toHaveBeenCalled()
    expect(phaseFreeCounts.map(({ value }) => value)).toEqual([1, 1, 1])
    harness.workflow.dispose()
    expect(phaseFreeCounts.map(({ value }) => value)).toEqual([1, 1, 1])
  })
})

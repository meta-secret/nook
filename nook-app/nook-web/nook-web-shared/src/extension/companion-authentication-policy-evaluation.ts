/* eslint-disable nook-typed-api/no-raw-object-arguments, max-params -- This browser transport adapter preserves indexed typed policy batches across the runtime boundary. */
import type {
  AuthenticationAdvanceControlObservation,
  AuthenticationControlTransportability,
  AuthenticationDetailedPasskeyControlCandidateObservation,
  AuthenticationDisplayProgress,
  AuthenticationImplicitSubmitActuationObservation,
  AuthenticationPageObservationFacts,
} from "./nook-companion-wasm/nook_companion_wasm.js";
import {
  CompanionWasmSessionMessageType,
  type CompanionWasmSessionResponse,
} from "./companion-wasm-runtime-messages";
import {
  CompanionWasmRuntimeDeliveryKind,
  sendCompanionWasmRuntimeMessage,
  type CompanionWasmRuntimeDelivery,
} from "./companion-wasm-runtime-transport";

const MAX_COMPANION_AUTHENTICATION_POLICY_PAYLOAD_BYTES = 128 * 1024;

export type CompanionAuthenticationPolicyEvaluationRequest = {
  readonly transportability: readonly AuthenticationControlTransportability[];
  readonly advanceControls: readonly AuthenticationAdvanceControlObservation[];
  readonly passwordDisclosureControls: readonly AuthenticationAdvanceControlObservation[];
  readonly passkeyCandidates: readonly AuthenticationDetailedPasskeyControlCandidateObservation[];
  readonly pageFacts: readonly AuthenticationPageObservationFacts[];
  readonly implicitSubmissions: readonly AuthenticationImplicitSubmitActuationObservation[];
};

export type AuthenticationPolicyInputs = {
  transportability: AuthenticationControlTransportability[];
  advanceControls: AuthenticationAdvanceControlObservation[];
  passwordDisclosureControls: AuthenticationAdvanceControlObservation[];
  passkeyCandidates: AuthenticationDetailedPasskeyControlCandidateObservation[];
  pageFacts: AuthenticationPageObservationFacts[];
  implicitSubmissions: AuthenticationImplicitSubmitActuationObservation[];
};

type PolicyPayloadBatch = {
  payload: AuthenticationPolicyInputs;
  transportabilityIndices: number[];
  advanceControlIndices: number[];
  passwordDisclosureControlIndices: number[];
  passkeyCandidateIndices: number[];
  pageFactsIndices: number[];
  implicitSubmissionIndices: number[];
};

enum PolicyPayloadEntryKind {
  Transportability = "transportability",
  AdvanceControl = "advanceControl",
  PasswordDisclosureControl = "passwordDisclosureControl",
  PasskeyCandidate = "passkeyCandidate",
  PageFacts = "pageFacts",
  ImplicitSubmission = "implicitSubmission",
}

type PolicyPayloadEntry =
  | {
      kind: PolicyPayloadEntryKind.Transportability;
      index: number;
      value: AuthenticationControlTransportability;
    }
  | {
      kind: PolicyPayloadEntryKind.AdvanceControl;
      index: number;
      value: AuthenticationAdvanceControlObservation;
    }
  | {
      kind: PolicyPayloadEntryKind.PasswordDisclosureControl;
      index: number;
      value: AuthenticationAdvanceControlObservation;
    }
  | {
      kind: PolicyPayloadEntryKind.PasskeyCandidate;
      index: number;
      value: AuthenticationDetailedPasskeyControlCandidateObservation;
    }
  | {
      kind: PolicyPayloadEntryKind.PageFacts;
      index: number;
      value: AuthenticationPageObservationFacts;
    }
  | {
      kind: PolicyPayloadEntryKind.ImplicitSubmission;
      index: number;
      value: AuthenticationImplicitSubmitActuationObservation;
    };

export function createAuthenticationPolicyInputs(): AuthenticationPolicyInputs {
  return {
    transportability: [],
    advanceControls: [],
    passwordDisclosureControls: [],
    passkeyCandidates: [],
    pageFacts: [],
    implicitSubmissions: [],
  };
}

function emptyPolicyPayloadBatch(): PolicyPayloadBatch {
  return {
    payload: createAuthenticationPolicyInputs(),
    transportabilityIndices: [],
    advanceControlIndices: [],
    passwordDisclosureControlIndices: [],
    passkeyCandidateIndices: [],
    pageFactsIndices: [],
    implicitSubmissionIndices: [],
  };
}

export function authenticationPolicyInputsAreEmpty(
  payload: CompanionAuthenticationPolicyEvaluationRequest,
): boolean {
  return (
    payload.transportability.length === 0 &&
    payload.advanceControls.length === 0 &&
    payload.passwordDisclosureControls.length === 0 &&
    payload.passkeyCandidates.length === 0 &&
    payload.pageFacts.length === 0 &&
    payload.implicitSubmissions.length === 0
  );
}

type PageFactComparison = {
  readonly initial: readonly AuthenticationPageObservationFacts[];
  readonly settled: readonly AuthenticationPageObservationFacts[];
  readonly response: {
    readonly pageFactsPriorities: readonly number[];
    readonly pageFactsAdmissibility: readonly boolean[];
  };
};

// Both projections are from one preparation. Zero and false are also the
// transport defaults for omitted entries, so those always require a retry.
export function settledFactsAlreadyAdmitted({
  initial,
  settled,
  response,
}: PageFactComparison): boolean {
  return (
    initial.length === settled.length &&
    settled.every((facts, index) => {
      const priority = response.pageFactsPriorities[index];
      return (
        response.pageFactsAdmissibility[index] === true &&
        typeof priority === "number" &&
        priority > 0 &&
        JSON.stringify(facts) === JSON.stringify(initial[index])
      );
    })
  );
}

function policyPayloadBytes(payload: AuthenticationPolicyInputs): number {
  return new TextEncoder().encode(JSON.stringify(payload)).byteLength;
}

function appendPolicyPayloadEntry(
  batch: PolicyPayloadBatch,
  entry: PolicyPayloadEntry,
): boolean {
  switch (entry.kind) {
    case PolicyPayloadEntryKind.Transportability:
      batch.payload.transportability.push(entry.value);
      batch.transportabilityIndices.push(entry.index);
      break;
    case PolicyPayloadEntryKind.AdvanceControl:
      batch.payload.advanceControls.push(entry.value);
      batch.advanceControlIndices.push(entry.index);
      break;
    case PolicyPayloadEntryKind.PasswordDisclosureControl:
      batch.payload.passwordDisclosureControls.push(entry.value);
      batch.passwordDisclosureControlIndices.push(entry.index);
      break;
    case PolicyPayloadEntryKind.PasskeyCandidate:
      batch.payload.passkeyCandidates.push(entry.value);
      batch.passkeyCandidateIndices.push(entry.index);
      break;
    case PolicyPayloadEntryKind.PageFacts:
      batch.payload.pageFacts.push(entry.value);
      batch.pageFactsIndices.push(entry.index);
      break;
    case PolicyPayloadEntryKind.ImplicitSubmission:
      batch.payload.implicitSubmissions.push(entry.value);
      batch.implicitSubmissionIndices.push(entry.index);
  }
  if (
    policyPayloadBytes(batch.payload) <=
    MAX_COMPANION_AUTHENTICATION_POLICY_PAYLOAD_BYTES
  ) {
    return true;
  }
  switch (entry.kind) {
    case PolicyPayloadEntryKind.Transportability:
      batch.payload.transportability.pop();
      batch.transportabilityIndices.pop();
      break;
    case PolicyPayloadEntryKind.AdvanceControl:
      batch.payload.advanceControls.pop();
      batch.advanceControlIndices.pop();
      break;
    case PolicyPayloadEntryKind.PasswordDisclosureControl:
      batch.payload.passwordDisclosureControls.pop();
      batch.passwordDisclosureControlIndices.pop();
      break;
    case PolicyPayloadEntryKind.PasskeyCandidate:
      batch.payload.passkeyCandidates.pop();
      batch.passkeyCandidateIndices.pop();
      break;
    case PolicyPayloadEntryKind.PageFacts:
      batch.payload.pageFacts.pop();
      batch.pageFactsIndices.pop();
      break;
    case PolicyPayloadEntryKind.ImplicitSubmission:
      batch.payload.implicitSubmissions.pop();
      batch.implicitSubmissionIndices.pop();
  }
  return false;
}

function policyPayloadEntries(
  request: CompanionAuthenticationPolicyEvaluationRequest,
): PolicyPayloadEntry[] {
  return [
    ...request.transportability.map((value, index): PolicyPayloadEntry => ({
      kind: PolicyPayloadEntryKind.Transportability,
      index,
      value,
    })),
    ...request.advanceControls.map((value, index): PolicyPayloadEntry => ({
      kind: PolicyPayloadEntryKind.AdvanceControl,
      index,
      value,
    })),
    ...request.passwordDisclosureControls.map(
      (value, index): PolicyPayloadEntry => ({
        kind: PolicyPayloadEntryKind.PasswordDisclosureControl,
        index,
        value,
      }),
    ),
    ...request.passkeyCandidates.map((value, index): PolicyPayloadEntry => ({
      kind: PolicyPayloadEntryKind.PasskeyCandidate,
      index,
      value,
    })),
    ...request.pageFacts.map((value, index): PolicyPayloadEntry => ({
      kind: PolicyPayloadEntryKind.PageFacts,
      index,
      value,
    })),
    ...request.implicitSubmissions.map((value, index): PolicyPayloadEntry => ({
      kind: PolicyPayloadEntryKind.ImplicitSubmission,
      index,
      value,
    })),
  ];
}

function policyPayloadBatches(
  request: CompanionAuthenticationPolicyEvaluationRequest,
): PolicyPayloadBatch[] {
  const batches: PolicyPayloadBatch[] = [];
  let batch = emptyPolicyPayloadBatch();
  for (const entry of policyPayloadEntries(request)) {
    if (appendPolicyPayloadEntry(batch, entry)) continue;
    if (!authenticationPolicyInputsAreEmpty(batch.payload)) batches.push(batch);
    batch = emptyPolicyPayloadBatch();
    // An individually oversized untrusted entry is omitted and fails closed.
    void appendPolicyPayloadEntry(batch, entry);
  }
  if (
    !authenticationPolicyInputsAreEmpty(batch.payload) ||
    batches.length === 0
  ) {
    batches.push(batch);
  }
  return batches;
}

type PolicyDelivery = CompanionWasmRuntimeDelivery<PolicyReply> & {
  readonly complete: boolean;
};
type PolicyReply = Extract<
  CompanionWasmSessionResponse,
  { readonly pageFactsPriorities: readonly number[] }
>;

function policyReplyComplete(
  request: CompanionAuthenticationPolicyEvaluationRequest,
  response: PolicyReply,
): boolean {
  for (const kind of [
    "transportability",
    "advanceControls",
    "passwordDisclosureControls",
    "passkeyCandidates",
    "implicitSubmissions",
    "pageFactsAdmissibility",
  ] as const) {
    const expected =
      kind === "pageFactsAdmissibility" ? request.pageFacts : request[kind];
    const values = response[kind];
    if (
      !Array.isArray(values) ||
      values.length !== expected.length ||
      !expected.every((_, index) => typeof values[index] === "boolean")
    )
      return false;
  }
  return (
    Array.isArray(response.pageFactsPriorities) &&
    response.pageFactsPriorities.length === request.pageFacts.length &&
    request.pageFacts.every((_, index) =>
      Number.isFinite(response.pageFactsPriorities[index]),
    )
  );
}

type PolicyEvaluation =
  | CompanionAuthenticationPolicyEvaluationRequest
  | (CompanionAuthenticationPolicyEvaluationRequest & {
      readonly isCurrent: () => boolean;
    });

export async function evaluateCompanionAuthenticationPolicies(
  browser: typeof globalThis,
  request: PolicyEvaluation,
): Promise<PolicyDelivery> {
  const transportability = request.transportability.map(() => false);
  const advanceControls = request.advanceControls.map(() => false);
  const passwordDisclosureControls = request.passwordDisclosureControls.map(
    () => false,
  );
  const passkeyCandidates = request.passkeyCandidates.map(() => false);
  const pageFactsPriorities = request.pageFacts.map(() => 0);
  const pageFactsAdmissibility = request.pageFacts.map(() => false);
  const implicitSubmissions = request.implicitSubmissions.map(() => false);
  let activityProgress: readonly AuthenticationDisplayProgress[] = [];
  let delivered = false;
  const batches = policyPayloadBatches(request);
  let complete = false;
  for (const batch of batches) {
    if ("isCurrent" in request && !request.isCurrent())
      return { kind: CompanionWasmRuntimeDeliveryKind.Unavailable, complete: false };
    const delivery = await sendCompanionWasmRuntimeMessage(browser, {
      type: CompanionWasmSessionMessageType.EvaluateAuthenticationPolicies,
      payload: batch.payload,
      origin: browser.location.origin,
    });
    if (
      delivery.kind !== CompanionWasmRuntimeDeliveryKind.Delivered ||
      !delivery.response ||
      typeof delivery.response !== "object" ||
      !("transportability" in delivery.response) ||
      !("advanceControls" in delivery.response) ||
      !("passwordDisclosureControls" in delivery.response) ||
      !("passkeyCandidates" in delivery.response) ||
      !("pageFactsPriorities" in delivery.response) ||
      !("pageFactsAdmissibility" in delivery.response) ||
      !("activityProgress" in delivery.response) ||
      !("implicitSubmissions" in delivery.response) ||
      !Array.isArray(delivery.response.transportability) ||
      !Array.isArray(delivery.response.advanceControls) ||
      !Array.isArray(delivery.response.passwordDisclosureControls) ||
      !Array.isArray(delivery.response.passkeyCandidates) ||
      !Array.isArray(delivery.response.pageFactsPriorities) ||
      !Array.isArray(delivery.response.pageFactsAdmissibility) ||
      !Array.isArray(delivery.response.activityProgress) ||
      !Array.isArray(delivery.response.implicitSubmissions)
    ) {
      continue;
    }
    delivered = true;
    const response = delivery.response;
    // Preserve conservative defaults for split, omitted or failed entries.
    // Only an intact single reply can witness unchanged passive presentation.
    complete = batches.length === 1 && policyReplyComplete(request, response);
    if (activityProgress.length === 0)
      activityProgress = response.activityProgress;
    batch.transportabilityIndices.forEach((target, index) => {
      transportability[target] = response.transportability[index] === true;
    });
    batch.advanceControlIndices.forEach((target, index) => {
      advanceControls[target] = response.advanceControls[index] === true;
    });
    batch.passwordDisclosureControlIndices.forEach((target, index) => {
      passwordDisclosureControls[target] =
        response.passwordDisclosureControls[index] === true;
    });
    batch.passkeyCandidateIndices.forEach((target, index) => {
      passkeyCandidates[target] = response.passkeyCandidates[index] === true;
    });
    batch.pageFactsIndices.forEach((target, index) => {
      const priority = response.pageFactsPriorities[index];
      pageFactsPriorities[target] = typeof priority === "number" ? priority : 0;
      pageFactsAdmissibility[target] =
        response.pageFactsAdmissibility[index] === true;
    });
    batch.implicitSubmissionIndices.forEach((target, index) => {
      implicitSubmissions[target] =
        response.implicitSubmissions[index] === true;
    });
  }
  return delivered
    ? {
        kind: CompanionWasmRuntimeDeliveryKind.Delivered,
        complete,
        response: {
          transportability,
          advanceControls,
          passwordDisclosureControls,
          passkeyCandidates,
          pageFactsPriorities,
          pageFactsAdmissibility,
          activityProgress,
          implicitSubmissions,
        },
      }
    : { kind: CompanionWasmRuntimeDeliveryKind.Unavailable, complete: false };
}

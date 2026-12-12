import { Effect } from "effect";
import { WorkflowPolicyDecisions } from "./workflow-policy-decisions";
import type {
  PasswordFormObservation,
  AuthenticationObservationFactsRequest,
  PageControlObservationRequest,
} from "./password-form-observation-types";
import { WorkflowObservationPass } from "./password-form-observation-pass";
export type {
  PasswordFormSummary,
  PasswordFormObservation,
  AuthenticationObservationFactsRequest,
  PageControlObservationRequest,
} from "./password-form-observation-types";
import type { AuthenticationAuthenticatorSetupObservation } from "./nook-companion-wasm/nook_companion_wasm.js";
/* eslint-disable @typescript-eslint/no-restricted-types, nook-typed-api/no-raw-object-arguments, max-params -- DOM policy collection uses browser-owned object contracts and callback shapes at this boundary. */
import { PasswordFormSummaryObservation } from "./password-form-summary-observation";
import {
  PasswordAuthenticationWorkflowFormSummary,
  type PasswordAuthenticationWorkflowFormSummaryDependencies,
} from "./password-authentication-workflow-form-summary";
import {
  authentication_advance_control_allows_password_disclosure_planning,
  authentication_advance_control_is_safe,
  authentication_control_transportable,
  authentication_page_observation_facts_priority,
  authentication_page_observation_facts_is_admissible,
  authentication_passkey_control_candidate_is_safe,
  authentication_workflow_activity_progress,
  authentication_implicit_submit_actuation_is_safe,
  AuthenticationWorkflowActivity,
} from "./nook-companion-wasm/nook_companion_wasm.js";
import type {
  AuthenticationAdvanceControlObservation,
  AuthenticationDetailedPasskeyControlCandidateObservation,
  AuthenticationDetailedPasskeyControlObservation,
  AuthenticationCredentialSubmissionObservation,
  AuthenticationPageObservationFacts,
  AuthenticationPasskeyControlObservation,
  AuthenticationControlTransportability,
  AuthenticationDisplayProgress,
} from "./nook-companion-wasm/nook_companion_wasm.js";
import { CompanionWasmRuntimeDeliveryKind } from "./companion-wasm-runtime-transport";
import {
  type AuthenticationPolicyInputs,
  authenticationPolicyInputsAreEmpty,
  createAuthenticationPolicyInputs,
  evaluateCompanionAuthenticationPolicies,
  settledFactsAlreadyAdmitted,
} from "./companion-authentication-policy-evaluation";
import {
  PasskeyControlLookupKind,
  PasswordFormScopeKind,
  passwordFieldDiscovery,
} from "./password-form-fields";
import type {
  ControlObservationAssociationRequest,
  LocalOwnedFormAdjacencyRequest,
  PasskeyControlLookup,
} from "./password-form-fields";
import {
  semanticSubmitControlSelector,
} from "./authentication-control-selectors";
import {
  AuthenticationSubmissionDestination,
  MAX_AUTHENTICATION_OBSERVED_FIELD_COUNT,
  PageControlSubmissionMethod,
  PasswordFormQueryKind,
  type LoginAdvanceControl,
  type PasswordFormScopeQuery,
  authenticationSubmissionControls,
} from "./password-form-submission-controls";
import { authenticationFactBounds } from "./authentication-fact-bounds";

const workflowActivities = [
  AuthenticationWorkflowActivity.ReadyLogin,
  AuthenticationWorkflowActivity.FillingLogin,
  AuthenticationWorkflowActivity.VerifyingLogin,
  AuthenticationWorkflowActivity.FillingAuthenticator,
  AuthenticationWorkflowActivity.SaveOffer,
] as const;

const passkeyControlAbsent =
  "absent" satisfies AuthenticationPasskeyControlObservation;

const passkeyControlPresent =
  "present" satisfies AuthenticationPasskeyControlObservation;

const credentialSubmissionAbsent =
  "absent" satisfies AuthenticationCredentialSubmissionObservation["kind"];

const credentialSubmissionObserved =
  "observed" satisfies AuthenticationCredentialSubmissionObservation["kind"];

type SemanticSubmitControlPair = [LoginAdvanceControl, LoginAdvanceControl];

type CompleteAuthenticationAdvanceControlObservation =
  AuthenticationAdvanceControlObservation & {
    readonly submissionMethod: PageControlSubmissionMethod;
  };

type PasskeyCandidateSafetyRequest = {
  readonly pass?: WorkflowObservationPass;
  candidate: { control: HTMLElement; explicitlyMarked: boolean };
  observation: PasswordFormObservation;
};

type WorkflowPageFactsRequest = {
  readonly observation: PasswordFormObservation;
  readonly pass: WorkflowObservationPass;
};

type PrepareCompanionWorkflowPoliciesRequest = {
  authenticatorSetupHint: AuthenticationAuthenticatorSetupObservation;
  backupCodesHint: boolean;
};

function companionExtensionRuntimePresent(): boolean {
  return typeof chrome === "object" && Boolean(chrome.runtime?.id);
}

type WorkflowPolicyRequest =
  | PrepareCompanionWorkflowPoliciesRequest
  | (PrepareCompanionWorkflowPoliciesRequest & { readonly isCurrent: () => boolean });

type WorkflowPolicyContext = {
  readonly self: PasswordFormWorkflowObservation;
};

/** Owns this browser host’s resources and interaction lifecycle. */
export class PasswordFormWorkflowObservation extends PasswordFormSummaryObservation {
  private collectingPolicies:
    | (AuthenticationPolicyInputs & PrepareCompanionWorkflowPoliciesRequest)
    | false = false;
  private collectingSettledPageFacts:
    AuthenticationPageObservationFacts[] | false = false;
  private decisions = new WorkflowPolicyDecisions();
  private preparation = 0;
  private completedPreparation = 0;
  private readonly activityProgress = new Map<
    AuthenticationWorkflowActivity,
    AuthenticationDisplayProgress
  >();
  private preparedWorkflowHints:
    PrepareCompanionWorkflowPoliciesRequest | false = false;

  authenticationActivityProgress(
    activity: AuthenticationWorkflowActivity,
  ): AuthenticationDisplayProgress | false {
    const cached = this.activityProgress.get(activity);
    if (cached) return cached;
    return companionExtensionRuntimePresent()
      ? false
      : authentication_workflow_activity_progress(activity);
  }

  private policyKey(request: object): string {
    return JSON.stringify(request);
  }

  private collectOrReadBooleanPolicy<Request extends object>(
    request: Request,
    collection: Request[] | false,
    cache: Map<string, boolean>,
    directPolicy: (request: Request) => boolean,
  ): boolean {
    const key = this.policyKey(request);
    if (collection) {
      if (!collection.some((candidate) => this.policyKey(candidate) === key)) {
        collection.push(request);
      }
      return true;
    }
    const cached = cache.get(key);
    if (typeof cached === "boolean") return cached;
    return companionExtensionRuntimePresent() ? false : directPolicy(request);
  }

  protected advanceControlIsSafe(
    request: AuthenticationAdvanceControlObservation,
  ): boolean {
    return this.collectOrReadBooleanPolicy(
      request,
      this.collectingPolicies ? this.collectingPolicies.advanceControls : false,
      this.decisions.advanceControls,
      authentication_advance_control_is_safe,
    );
  }

  protected advanceControlAllowsPasswordDisclosurePlanning(
    request: AuthenticationAdvanceControlObservation,
  ): boolean {
    return this.collectOrReadBooleanPolicy(
      request,
      this.collectingPolicies
        ? this.collectingPolicies.passwordDisclosureControls
        : false,
      this.decisions.passwordDisclosureControls,
      authentication_advance_control_allows_password_disclosure_planning,
    );
  }

  private passkeyCandidateIsSafe(
    request: AuthenticationDetailedPasskeyControlCandidateObservation,
  ): boolean {
    return this.collectOrReadBooleanPolicy(
      request,
      this.collectingPolicies
        ? this.collectingPolicies.passkeyCandidates
        : false,
      this.decisions.passkeyCandidates,
      authentication_passkey_control_candidate_is_safe,
    );
  }

  authenticationImplicitSubmitActuationIsSafe(
    facts: AuthenticationPageObservationFacts,
  ): boolean {
    const request = WorkflowPolicyDecisions.implicitObservation(facts);
    const cached = this.decisions.implicitSubmissions.get(
      this.policyKey(request),
    );
    if (typeof cached === "boolean") return cached;
    return companionExtensionRuntimePresent()
      ? false
      : authentication_implicit_submit_actuation_is_safe(request);
  }

  private collectWorkflowInputs(
    request: PrepareCompanionWorkflowPoliciesRequest,
  ): AuthenticationPolicyInputs {
    const collection = {
      ...createAuthenticationPolicyInputs(),
      authenticatorSetupHint: request.authenticatorSetupHint,
      backupCodesHint: request.backupCodesHint,
    };
    this.collectingPolicies = collection;
    try {
      this.summarizeAuthenticationWorkflowForms();
    } finally {
      this.collectingPolicies = false;
    }
    return collection;
  }

  get nextWorkflowPreparation(): number {
    return this.preparation + 1;
  }

  get completedWorkflowPreparation(): number {
    return this.completedPreparation;
  }

  matchesPreparedWorkflowInputs(
    request: PrepareCompanionWorkflowPoliciesRequest,
  ): boolean {
    return (
      this.completedPreparation !== 0 &&
      this.decisions.matchesDiscovery(this.collectWorkflowInputs(request))
    );
  }

  // Rust control decisions influence the settled page facts. Expose a draft
  // only during synchronous observation, never while another reply is pending.
  private settledFacts(
    draft: WorkflowPolicyDecisions,
  ): AuthenticationPolicyInputs {
    const inputs = createAuthenticationPolicyInputs();
    const previous = this.decisions;
    this.decisions = draft;
    this.collectingSettledPageFacts = inputs.pageFacts;
    try {
      this.summarizeAuthenticationWorkflowForms();
      return inputs;
    } finally {
      this.collectingSettledPageFacts = false;
      this.decisions = previous;
    }
  }

  private settledImplicit(
    draft: WorkflowPolicyDecisions,
  ): AuthenticationPolicyInputs {
    const inputs = createAuthenticationPolicyInputs();
    const previous = this.decisions;
    this.decisions = draft;
    try {
      const pass = new WorkflowObservationPass();
      for (const observation of this.summarizeAuthenticationWorkflowForms()) {
        const request: WorkflowPageFactsRequest = { observation, pass };
        inputs.implicitSubmissions.push(
          WorkflowPolicyDecisions.implicitObservation(this.passwordFormPageFacts(request)),
        );
      }
      return inputs;
    } finally {
      this.decisions = previous;
    }
  }

  prepareCompanionWorkflowPolicies(request: WorkflowPolicyRequest): Promise<void> {
    const preparation = ++this.preparation;
    const current = () =>
      preparation === this.preparation &&
      (!("isCurrent" in request) || request.isCurrent());
    this.completedPreparation = 0;
    this.decisions.clear();
    this.preparedWorkflowHints = {
      authenticatorSetupHint: request.authenticatorSetupHint,
      backupCodesHint: request.backupCodesHint,
    };
    const inputs = this.collectWorkflowInputs(request);
    // An empty request only supplies invariant Rust display progress.
    if (
      authenticationPolicyInputsAreEmpty(inputs) &&
      workflowActivities.every((activity) => this.activityProgress.has(activity))
    ) return Promise.resolve();

    inputs.implicitSubmissions = inputs.pageFacts.map(WorkflowPolicyDecisions.implicitObservation);
    const evaluate = (batch: AuthenticationPolicyInputs) =>
      Effect.promise(() => {
        const evaluation = { ...batch, isCurrent: current };
        return evaluateCompanionAuthenticationPolicies(this.browser, evaluation);
      });
    const context: WorkflowPolicyContext = { self: this };
    return Effect.runPromise(
      Effect.gen(context, function* () {
        const delivery = yield* evaluate(inputs);
        if (!current()) return;
        this.activityProgress.clear();
        switch (delivery.kind) {
          case CompanionWasmRuntimeDeliveryKind.Unavailable:
            return;
          case CompanionWasmRuntimeDeliveryKind.Delivered:
            break;
        }
        const response = delivery.response;
        const projection = { inputs, decisions: response };
        const draft = new WorkflowPolicyDecisions();
        draft.apply(projection);
        workflowActivities.forEach((activity, index) => {
          const progress = response.activityProgress[index];
          if (progress) this.activityProgress.set(activity, progress);
        });

        // Live facts are rebuilt after delivery even on an initially empty page.
        const settled = this.settledFacts(draft);
        if (!settled.pageFacts.length) return;
        const comparison = {
          initial: inputs.pageFacts,
          settled: settled.pageFacts,
          response,
        };
        if (delivery.complete && settledFactsAlreadyAdmitted(comparison)) {
          draft.applyImplicit(projection);
          this.decisions = draft;
          if (this.activityProgress.size === workflowActivities.length)
            this.completedPreparation = preparation;
          return;
        }

        // Changed, denied and incomplete projections require fresh Rust
        // decisions. Never publish the speculative implicit results here.
        const admission = yield* evaluate(settled);
        if (!current()) return;
        switch (admission.kind) {
          case CompanionWasmRuntimeDeliveryKind.Unavailable:
            return;
          case CompanionWasmRuntimeDeliveryKind.Delivered:
            break;
        }
        const facts = { facts: settled.pageFacts, decisions: admission.response };
        draft.applyPageFacts(facts);
        const live = this.settledImplicit(draft);
        if (!live.implicitSubmissions.length) return;
        const implicit = yield* evaluate(live);
        if (!current()) return;
        switch (implicit.kind) {
          case CompanionWasmRuntimeDeliveryKind.Unavailable:
            return;
          case CompanionWasmRuntimeDeliveryKind.Delivered:
            break;
        }
        const checked = this.settledImplicit(draft);
        if (this.policyKey(checked.implicitSubmissions) !== this.policyKey(live.implicitSubmissions))
          return;
        const approved = { inputs: live, decisions: implicit.response };
        draft.applyImplicit(approved);
        this.decisions = draft;
      }),
    );
  }

  private passwordFormPriority(facts: AuthenticationPageObservationFacts): number {
    if (this.collectingPolicies || this.collectingSettledPageFacts) {
      this.collectPageFactsPolicy(facts);
      return 0;
    }
    const cached = this.decisions.pageFactsPriorities.get(
      this.policyKey(facts),
    );
    if (typeof cached === "number") return cached;
    return companionExtensionRuntimePresent()
      ? 0
      : authentication_page_observation_facts_priority(facts);
  }

  private passwordFormPageFacts({
    observation,
    pass,
  }: WorkflowPageFactsRequest): AuthenticationPageObservationFacts {
    const preparedHints = this.collectingPolicies || this.preparedWorkflowHints;
    const factsRequest: AuthenticationObservationFactsRequest = {
      observation,
      pass,
      authenticatorSetupHint: preparedHints
        ? preparedHints.authenticatorSetupHint
        : "absent",
      backupCodesCopy:
        preparedHints && preparedHints.backupCodesHint
          ? "Save backup codes"
          : "",
    };
    return this.authenticationPageObservationFacts(factsRequest);
  }

  private collectPageFactsPolicy(
    facts: AuthenticationPageObservationFacts,
  ): void {
    const collection = this.collectingPolicies
      ? this.collectingPolicies.pageFacts
      : this.collectingSettledPageFacts;
    if (!collection) return;
    const key = this.policyKey(facts);
    if (!collection.some((candidate) => this.policyKey(candidate) === key)) {
      collection.push(facts);
    }
  }

  private passwordFormIsAdmissible(
    facts: AuthenticationPageObservationFacts,
  ): boolean {
    if (this.collectingPolicies || this.collectingSettledPageFacts) {
      this.collectPageFactsPolicy(facts);
      return true;
    }
    if (!this.preparedWorkflowHints) return true;
    return this.authenticationPageObservationFactsIsAdmissible(facts);
  }

  authenticationPageObservationFactsIsAdmissible(
    facts: AuthenticationPageObservationFacts,
  ): boolean {
    const cached = this.decisions.pageFactsAdmissibility.get(
      this.policyKey(facts),
    );
    if (typeof cached === "boolean") return cached;
    return companionExtensionRuntimePresent()
      ? false
      : authentication_page_observation_facts_is_admissible(facts);
  }

  protected scopedAdvanceControls(
    observation: PasswordFormObservation,
  ): LoginAdvanceControl[] {
    const pass = new WorkflowObservationPass();
    return pass.controlsFor(observation);
  }

  protected semanticSubmitControlsFirst(
    ...pair: SemanticSubmitControlPair
  ): number {
    return (
      Number(pair[1].matches(semanticSubmitControlSelector)) -
      Number(pair[0].matches(semanticSubmitControlSelector))
    );
  }

  private pageControlObservation({
    observation,
    control,
    authenticationUsername,
    explicitlyLocallyScoped = false,
    semanticSubmitControlCount,
  }: PageControlObservationRequest): CompleteAuthenticationAdvanceControlObservation {
    const semanticSubmit = control.matches(semanticSubmitControlSelector);
    const controlForm =
      authenticationSubmissionControls.associatedAuthenticationForm(control);
    const owned = controlForm.kind === PasswordFormScopeKind.Owned;
    const observedFormIdentityRequest: Parameters<
      typeof authenticationSubmissionControls.observedFormIdentity
    >[0] = {
      root: observation.root,
      formScope: observation.formScope,
    };
    const destinationIdentityRequest: Parameters<
      typeof authenticationSubmissionControls.controlDestinationIdentity
    >[0] = {
      control,
      formScope: observation.formScope,
    };

    return {
      actionability: authenticationSubmissionControls.controlIsInert(control)
        ? "inert"
        : "actionable",
      ownership: owned
        ? "owned-form"
        : explicitlyLocallyScoped ||
            (observation.root !== this.browser.document &&
              observation.root.contains(control))
          ? "locally-scoped"
          : "unowned",
      semantics: semanticSubmit ? "semantic-submit" : "activation",
      authenticationUsername,
      passwordFieldCount: observation.summary.passwordFieldCount,
      newPasswordFieldCount: observation.summary.newPasswordFieldCount,
      oneTimeCodeFieldCount: observation.summary.oneTimeCodeFieldCount,
      semanticSubmitControlCount,
      sourceOrigin: this.browser.location.origin,
      formIdentity: owned
        ? authenticationSubmissionControls.ownedFormIdentity(controlForm.owner)
        : authenticationSubmissionControls.observedFormIdentity(
            observedFormIdentityRequest,
          ),
      destinationIdentity:
        authenticationSubmissionControls.controlDestinationIdentity(
          destinationIdentityRequest,
        ),
      label: authenticationSubmissionControls.controlLabel(control),
      machineIdentity:
        authenticationSubmissionControls.controlMachineIdentity(control),
      submissionMethod:
        authenticationSubmissionControls.controlSubmissionMethod(control),
      submissionDestinationSource:
        AuthenticationSubmissionDestination.source(control),
    };
  }

  protected transportableControlObservation(
    request: PageControlObservationRequest,
  ): AuthenticationAdvanceControlObservation[] {
    const observation = this.pageControlObservation(request);
    const transportabilityRequest: AuthenticationControlTransportability = {
      submissionMethod: observation.submissionMethod,
      usernameFieldCount: request.observation.summary.usernameFieldCount,
      passwordFieldCount: request.observation.summary.passwordFieldCount,
    };
    if (
      !this.collectOrReadBooleanPolicy(
        transportabilityRequest,
        this.collectingPolicies
          ? this.collectingPolicies.transportability
          : false,
        this.decisions.transportability,
        authentication_control_transportable,
      )
    )
      return [];
    return authenticationFactBounds.controlTextsFit([
      observation.sourceOrigin,
      observation.formIdentity,
      observation.label,
    ]) &&
      authenticationFactBounds.machineIdentityFits(
        authenticationSubmissionControls.controlMachineIdentity(
          request.control,
        ),
      )
      ? [observation]
      : [];
  }

  private passkeyCandidateIsRustSafe({
    pass = new WorkflowObservationPass(),
    candidate,
    observation,
  }: PasskeyCandidateSafetyRequest): boolean {
    const { control, explicitlyMarked } = candidate;
    if (!authenticationSubmissionControls.isRenderedControl(control))
      return false;
    const adjacencyRequest: LocalOwnedFormAdjacencyRequest | false =
      observation.formScope.kind === PasswordFormScopeKind.Owned
        ? { control, owner: observation.formScope.owner }
        : false;
    const observationRequest: PageControlObservationRequest = {
      observation,
      control,
      authenticationUsername: passwordFieldDiscovery.evidenceForUsernames(
        pass.fields.forScope(observation).usernameFields,
      ),
      semanticSubmitControlCount:
        authenticationSubmissionControls.countedSemanticSubmitControls(
          pass.controlsFor(observation),
        ),
      explicitlyLocallyScoped:
        (observation.root === this.browser.document &&
          observation.formScope.kind === PasswordFormScopeKind.Unowned) ||
        Boolean(
          adjacencyRequest &&
          passwordFieldDiscovery.isLocallyAdjacentToOwnedForm(adjacencyRequest),
        ),
    };
    const [transported] =
      this.transportableControlObservation(observationRequest);
    if (!transported) return false;
    const safetyRequest: AuthenticationDetailedPasskeyControlCandidateObservation =
      {
        kind: explicitlyMarked ? "explicitly-marked" : "labeled",
        observation: transported,
      };
    return this.collectOrReadBooleanPolicy(
      safetyRequest,
      this.collectingPolicies
        ? this.collectingPolicies.passkeyCandidates
        : false,
      this.decisions.passkeyCandidates,
      authentication_passkey_control_candidate_is_safe,
    );
  }

  findWorkflowPasskeyControl(
    observation: PasswordFormObservation,
  ): PasskeyControlLookup {
    const liveSummaryRequest: PasswordFormScopeQuery = {
      kind: PasswordFormQueryKind.Scoped,
      root: observation.root,
      formScope: observation.formScope,
    };
    const liveObservation: PasswordFormObservation = {
      ...observation,
      summary: this.summarizeRoot(liveSummaryRequest),
    };
    const candidate = passwordFieldDiscovery
      .findPasskeyControls(WorkflowObservationPass.controlRoot(liveObservation))
      .find((passkeyCandidate) => {
        const associationRequest: ControlObservationAssociationRequest = {
          control: passkeyCandidate.control,
          formScope: liveObservation.formScope,
          root: liveObservation.root,
        };

        const safetyRequest: PasskeyCandidateSafetyRequest = {
          candidate: passkeyCandidate,
          observation: liveObservation,
        };
        return (
          passwordFieldDiscovery.controlAssociatesWithObservation(
            associationRequest,
          ) && this.passkeyCandidateIsRustSafe(safetyRequest)
        );
      });
    return candidate
      ? { kind: PasskeyControlLookupKind.Found, control: candidate.control }
      : { kind: PasskeyControlLookupKind.Absent };
  }

  authenticationPageObservationFacts({
    pass = new WorkflowObservationPass(),
    observation,
    fieldQuery = {
      kind: PasswordFormQueryKind.Scoped,
      root: observation.root,
      formScope: observation.formScope,
    },
    authenticatorSetupHint,
    backupCodesHint = false,
    backupCodesCopy,
  }: AuthenticationObservationFactsRequest): AuthenticationPageObservationFacts {
    const controlRoot = WorkflowObservationPass.controlRoot(observation);
    const observedFields = pass.fields.forScope(observation);
    const authenticationUsername = passwordFieldDiscovery.evidenceForUsernames(
      observedFields.usernameFields,
    );
    const advanceControls = pass.controlsFor(observation).sort(
      this.semanticSubmitControlsFirst.bind(this),
    );
    const semanticSubmitControlCount = Math.min(
      advanceControls.filter((control) =>
        control.matches(semanticSubmitControlSelector),
      ).length,
      MAX_AUTHENTICATION_OBSERVED_FIELD_COUNT,
    );
    const passkeyControls = pass
      .passkeyCandidates(controlRoot)
      .filter(({ control }) => {
        const associationRequest: ControlObservationAssociationRequest = {
          control,
          formScope: observation.formScope,
          root: observation.root,
        };
        return passwordFieldDiscovery.controlAssociatesWithObservation(
          associationRequest,
        );
      });

    const { oneTimeCodeFields, passwordFields } = pass.fields.forScope(fieldQuery);
    const oneTimeCodeBoundRequest: Parameters<
      typeof authenticationSubmissionControls.boundAuthenticationControlObservations<string>
    >[0] = {
      candidates: oneTimeCodeFields.flatMap((field) =>
          ["oninput", "onchange"].flatMap((attribute) => {
            const handler = field.getAttribute(attribute);
            if (typeof handler !== "string") return [];
            const signal = `${attribute}=${handler}`;
            return authenticationFactBounds.controlTextFits(signal)
              ? [signal]
              : [];
          }),
        ),
      isPreferred: (signal) =>
        passwordFieldDiscovery.looksLikeOneTimeCodeAutoSubmitSignal(signal),
    };
    const oneTimeCodeHandlerSignals =
      authenticationSubmissionControls.boundAuthenticationControlObservations(
        oneTimeCodeBoundRequest,
      );
    const readonlyPasswordFieldCount = passwordFields.filter(
      (field) => field.readOnly,
    ).length;
    let detailedAdvanceControl: AuthenticationPageObservationFacts["detailedAdvanceControl"] =
      { kind: PasskeyControlLookupKind.Absent };
    const advanceObservations = advanceControls.flatMap((control) => {
      const observationRequest: PageControlObservationRequest = {
        observation,
        control,
        authenticationUsername,
        semanticSubmitControlCount,
      };
      return this.transportableControlObservation(observationRequest);
    });
    advanceObservations.forEach((candidate) =>
      this.advanceControlAllowsPasswordDisclosurePlanning(candidate),
    );
    const advanceBoundRequest: Parameters<
      typeof authenticationSubmissionControls.boundAuthenticationControlObservations<
        (typeof advanceObservations)[number]
      >
    >[0] = {
      candidates: advanceObservations,
      isPreferred: (candidate) =>
        candidate.actionability === "actionable" &&
        this.advanceControlIsSafe(candidate),
      // Keep the form's submitter ahead of auxiliary controls even while a
      // framework disables it until credential input. The observation grants
      // no actuation authority until a fresh actionable revalidation.
      isNextPreferred: (candidate) => candidate.semantics === "semantic-submit",
    };
    const boundedAdvanceObservations =
      authenticationSubmissionControls.boundAuthenticationControlObservations(
        advanceBoundRequest,
      );
    if (boundedAdvanceObservations.length > 0) {
      detailedAdvanceControl = {
        kind: "observed",
        observations: boundedAdvanceObservations,
      };
    }
    let detailedPasskeyControl: AuthenticationDetailedPasskeyControlObservation =
      { kind: PasskeyControlLookupKind.Absent };
    const passkeyCandidates = passkeyControls.flatMap(
      ({ control, explicitlyMarked }) => {
        const adjacencyRequest: LocalOwnedFormAdjacencyRequest | false =
          observation.formScope.kind === PasswordFormScopeKind.Owned
            ? { control, owner: observation.formScope.owner }
            : false;
        const observationRequest: PageControlObservationRequest = {
          observation,
          control,
          authenticationUsername,
          semanticSubmitControlCount,
          explicitlyLocallyScoped:
            (observation.root === this.browser.document &&
              observation.formScope.kind === PasswordFormScopeKind.Unowned) ||
            Boolean(
              adjacencyRequest &&
              passwordFieldDiscovery.isLocallyAdjacentToOwnedForm(
                adjacencyRequest,
              ),
            ),
        };
        return this.transportableControlObservation(observationRequest).map(
          (candidateObservation) =>
            ({
              kind: explicitlyMarked ? "explicitly-marked" : "labeled",
              observation: candidateObservation,
            }) as AuthenticationDetailedPasskeyControlCandidateObservation,
        );
      },
    );
    const passkeyBoundRequest: Parameters<
      typeof authenticationSubmissionControls.boundAuthenticationControlObservations<
        (typeof passkeyCandidates)[number]
      >
    >[0] = {
      candidates: passkeyCandidates,
      isPreferred: (candidate) =>
        candidate.observation.actionability === "actionable" &&
        this.passkeyCandidateIsSafe(candidate),
      isNextPreferred: (candidate) =>
        candidate.observation.actionability === "actionable",
    };
    const boundedPasskeyCandidates =
      authenticationSubmissionControls.boundAuthenticationControlObservations(
        passkeyBoundRequest,
      );
    if (boundedPasskeyCandidates.length > 0) {
      detailedPasskeyControl = {
        kind: "candidates",
        observation: boundedPasskeyCandidates,
      };
    }

    const contextFormIdentityRequest: Parameters<
      typeof authenticationSubmissionControls.observedFormIdentity
    >[0] = {
      root: observation.root,
      formScope: observation.formScope,
    };
    const contextFormIdentity =
      authenticationSubmissionControls.observedFormIdentity(
        contextFormIdentityRequest,
      );
    const contextDestinationIdentity =
      authenticationSubmissionControls.observedFormDestination(
        observation.formScope,
      );
    const implicitSubmissionAvailable =
      observation.formScope.kind === PasswordFormScopeKind.Owned &&
      !passwordFieldDiscovery.ownedObservationIsLocallyBounded(observation) &&
      !boundedAdvanceObservations.some(
        (candidate) =>
          candidate.actionability === "actionable" &&
          this.advanceControlIsSafe(candidate),
      ) &&
      !advanceControls.some(
        (control) =>
          control.matches(semanticSubmitControlSelector) &&
          !authenticationSubmissionControls.controlIsInert(control),
      ) &&
      !(
        observation.summary.currentPasswordFieldCount +
          observation.summary.genericPasswordFieldCount +
          observation.summary.newPasswordFieldCount >
          0 &&
        authenticationSubmissionControls.formBlocksCredentialDisclosure(
          observation.formScope.owner,
        )
      );
    let credentialSubmission: AuthenticationCredentialSubmissionObservation = {
      kind: credentialSubmissionAbsent,
    };
    const selectedAdvanceObservation = boundedAdvanceObservations[0];
    const selectedSubmissionMethod =
      selectedAdvanceObservation?.submissionMethod;
    if (
      selectedAdvanceObservation &&
      selectedAdvanceObservation.actionability === "actionable" &&
      selectedSubmissionMethod &&
      selectedSubmissionMethod !== PageControlSubmissionMethod.Absent
    ) {
      credentialSubmission = {
        kind: credentialSubmissionObserved,
        facts: {
          actionability: selectedAdvanceObservation.actionability,
          method: selectedSubmissionMethod,
          sourceOrigin: selectedAdvanceObservation.sourceOrigin,
          formIdentity: selectedAdvanceObservation.formIdentity,
          destinationIdentity: selectedAdvanceObservation.destinationIdentity,
        },
      };
    } else if (
      implicitSubmissionAvailable &&
      observation.formScope.kind === PasswordFormScopeKind.Owned
    ) {
      credentialSubmission = {
        kind: credentialSubmissionObserved,
        facts: {
          actionability: "actionable",
          method: authenticationSubmissionControls.formSubmissionMethod(
            observation.formScope.owner,
          ),
          sourceOrigin: this.browser.location.origin,
          formIdentity: contextFormIdentity,
          destinationIdentity: contextDestinationIdentity,
        },
      };
    }
    return {
      fields: {
        usernameFieldCount: observation.summary.usernameFieldCount,
        currentPasswordFieldCount:
          observation.summary.currentPasswordFieldCount,
        newPasswordFieldCount: observation.summary.newPasswordFieldCount,
        genericPasswordFieldCount:
          observation.summary.genericPasswordFieldCount,
        oneTimeCodeFieldCount: observation.summary.oneTimeCodeFieldCount,
        actionablePasswordFieldCount:
          passwordFields.length - readonlyPasswordFieldCount,
        readonlyPasswordFieldCount,
      },
      ceremony: {
        oneTimeCodeProgression: "advance-control-required",
        oneTimeCodeHandlerSignal: "",
        oneTimeCodeHandlerSignals,
        authenticationContext: {
          authenticationUsername,
          sourceOrigin: this.browser.location.origin,
          formIdentity: contextFormIdentity,
          destinationIdentity: contextDestinationIdentity,
        },
        manualCheckpoint: observation.summary.manualCheckpointPresent
          ? "present"
          : "absent",
        implicitSubmissionMethod:
          observation.formScope.kind === PasswordFormScopeKind.Owned &&
          !passwordFieldDiscovery.ownedObservationIsLocallyBounded(observation)
            ? authenticationSubmissionControls.formSubmissionMethod(
                observation.formScope.owner,
              )
            : PageControlSubmissionMethod.Absent,
        advanceControl: implicitSubmissionAvailable
          ? "implicit-submission"
          : "absent",
      },
      authenticator: {
        authenticatorSetup: authenticatorSetupHint,
        backupCodesCopy: ((
          ...[v = backupCodesHint ? "Save backup codes" : ""]
        ) => v)(backupCodesCopy),
        passkeyControl:
          passkeyControls.length > 0
            ? passkeyControlPresent
            : passkeyControlAbsent,
        passkeyAccountAvailability: "unavailable",
        matchingPasskeyAccountCount: 0,
        detailedPasskeyControl,
      },
      credentialSubmission,
      detailedAdvanceControl,
    };
  }

  summarizeAuthenticationWorkflowForms(): PasswordFormObservation[] {
    const pass = new WorkflowObservationPass();
    const facts = new Map<PasswordFormObservation, AuthenticationPageObservationFacts>();
    const observe = (observation: PasswordFormObservation) => {
      const previous = facts.get(observation);
      switch (true) {
        case typeof previous === "object":
          return previous;
        case true:
          break;
      }
      const request: WorkflowPageFactsRequest = { observation, pass };
      const current = this.passwordFormPageFacts(request);
      facts.set(observation, current);
      return current;
    };
    const summaryRequest: PasswordAuthenticationWorkflowFormSummaryDependencies =
      {
        browser: this.browser,
        pass,
        summarizeRoot: (scope) => this.summarizeRoot({ ...scope, pass }),
        observationPriority: (form) => this.passwordFormPriority(observe(form)),
        observationIsAdmissible: (form) => this.passwordFormIsAdmissible(observe(form)),
        passkeyControlIsSafe: (request) => this.passkeyCandidateIsRustSafe({ ...request, pass }),
      };
    return new PasswordAuthenticationWorkflowFormSummary(
      summaryRequest,
    ).summarize();
  }
}

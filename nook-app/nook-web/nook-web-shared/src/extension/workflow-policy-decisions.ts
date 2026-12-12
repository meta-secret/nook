import type { AuthenticationPolicyInputs } from "./companion-authentication-policy-evaluation";
import type { CompanionWasmSessionResponse } from "./companion-wasm-runtime-messages";

type WorkflowPolicyReply = Extract<
  CompanionWasmSessionResponse,
  { readonly pageFactsPriorities: readonly number[] }
>;
type FactProjection = {
  readonly facts: Readonly<AuthenticationPolicyInputs["pageFacts"]>;
  readonly decisions: WorkflowPolicyReply;
};
type PolicyProjection = {
  readonly inputs: AuthenticationPolicyInputs;
  readonly decisions: WorkflowPolicyReply;
};

/** Maps each Rust result back to the exact ordered inputs of one preparation. */
export class WorkflowPolicyDecisions {
  readonly transportability = new Map<string, boolean>();
  readonly advanceControls = new Map<string, boolean>();
  readonly passwordDisclosureControls = new Map<string, boolean>();
  readonly passkeyCandidates = new Map<string, boolean>();
  readonly pageFactsPriorities = new Map<string, number>();
  readonly pageFactsAdmissibility = new Map<string, boolean>();
  readonly implicitSubmissions = new Map<string, boolean>();

  static implicitObservation(
    facts: AuthenticationPolicyInputs["pageFacts"][number],
  ): AuthenticationPolicyInputs["implicitSubmissions"][number] {
    return {
      fields: facts.fields,
      ceremony: facts.ceremony,
      controlLabel: "",
      controlMachineIdentity: "",
    };
  }

  applyImplicit({ inputs, decisions }: PolicyProjection): void {
    for (const [index, request] of inputs.implicitSubmissions.entries()) {
      this.implicitSubmissions.set(
        JSON.stringify(request),
        decisions.implicitSubmissions[index] === true,
      );
    }
  }

  clear(): void {
    this.transportability.clear();
    this.advanceControls.clear();
    this.passwordDisclosureControls.clear();
    this.passkeyCandidates.clear();
    this.pageFactsPriorities.clear();
    this.pageFactsAdmissibility.clear();
    this.implicitSubmissions.clear();
  }

  apply({ inputs, decisions }: PolicyProjection): void {
    for (const kind of [
      "transportability",
      "advanceControls",
      "passwordDisclosureControls",
      "passkeyCandidates",
    ] as const) {
      for (const [index, request] of inputs[kind].entries()) {
        this[kind].set(
          JSON.stringify(request),
          decisions[kind][index] === true,
        );
      }
    }
    const projection: FactProjection = { facts: inputs.pageFacts, decisions };
    this.applyPageFacts(projection);
  }

  applyPageFacts({ facts, decisions }: FactProjection): void {
    this.pageFactsAdmissibility.clear();
    this.pageFactsPriorities.clear();
    for (const [index, request] of facts.entries()) {
      const key = JSON.stringify(request);
      const priority = decisions.pageFactsPriorities[index];
      if (typeof priority === "number")
        this.pageFactsPriorities.set(key, priority);
      this.pageFactsAdmissibility.set(
        key,
        decisions.pageFactsAdmissibility[index] === true,
      );
    }
  }

  // A passive comparison reads only the keys. It never returns an admission,
  // approves a control or modifies the results used by action revalidation.
  matchesDiscovery(inputs: AuthenticationPolicyInputs): boolean {
    if (inputs.pageFacts.length !== 1 || inputs.passkeyCandidates.length > 0)
      return false;
    for (const kind of [
      "transportability",
      "advanceControls",
      "passwordDisclosureControls",
      "passkeyCandidates",
      "pageFacts",
    ] as const) {
      const keys =
        kind === "pageFacts" ? this.pageFactsAdmissibility : this[kind];
      if (keys.size !== inputs[kind].length) return false;
      const previous = keys.keys();
      if (
        !inputs[kind].every(
          (value) => JSON.stringify(value) === previous.next().value,
        )
      )
        return false;
    }
    return true;
  }
}

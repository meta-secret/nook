/**
 * How the host presents the gate. Both hosts embed it in their own surface; they
 * differ in whether the gate is a numbered step of vault setup or a section a
 * host page has already introduced in its own words.
 */
export enum DeviceProtectionGateFrame {
  /** @public Used from Svelte templates; Knip cannot trace enum members there. */
  SetupStep = "setup-step",
  /** @public Used from Svelte templates; Knip cannot trace enum members there. */
  HostSection = "host-section",
  /** The host already titles and explains the step; the gate shows controls only. */
  Embedded = "embedded",
  /** Compact passkey controls in the three-layer onboarding guide. */
  Onboarding = "onboarding",
  /** An invite can add a fresh browser with an existing passkey. */
  Invitation = "invitation",
  /** A private Drive invitation enrolls this browser with a passkey. */
  DriveInvitation = "drive-invitation",
  /** First-run protection offers an existing passkey before enrollment. */
  FirstRun = "first-run",
}

export enum DeviceProtectionSetupWorkflow {
  /** @public Used from Svelte templates; Knip cannot trace enum members there. */
  Authenticate = "authenticate",
  /** @public Used from Svelte templates; Knip cannot trace enum members there. */
  Create = "create",
  /** Looking for an existing passkey ended without one: create one, or look
   * again. The web vault and the extension both lead here. */
  NotFound = "not-found",
}

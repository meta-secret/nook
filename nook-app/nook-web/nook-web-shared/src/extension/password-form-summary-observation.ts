import {
  passwordFieldDiscovery,
  type AutocompleteTokenMatchRequest,
} from "./password-form-fields";
import { PasswordFormFieldQuery } from "./password-form-summary-state";
import {
  PasswordFormQueryKind,
  type PasswordFormScopeQuery,
} from "./password-form-submission-controls";
import type { PasswordFormSummary } from "./password-forms";
import { Checkpoint, WorkflowObservationPass } from "./password-form-observation-pass";

type PasswordFormSummaryRequest = PasswordFormScopeQuery & {
  readonly pass?: WorkflowObservationPass;
};
export type PasswordFormSummaryObservationBrowser = {
  document: ParentNode;
  location: { href: string; origin: string };
};
/** Owns browser observations shared by the concrete authentication interaction. */
export class PasswordFormSummaryObservation<
  Browser extends PasswordFormSummaryObservationBrowser = typeof globalThis,
> {
  constructor(protected readonly browser: Browser) {}
  summarizeRoot(request: PasswordFormSummaryRequest): PasswordFormSummary {
    const { root, pass = new WorkflowObservationPass() } = request;
    const { passwordFields, usernameFields, oneTimeCodeFields } =
      pass.fields.forScope(new PasswordFormFieldQuery(request).query);
    const currentPasswordFieldCount = passwordFields.filter((field) => {
      const currentPasswordTokenRequest: AutocompleteTokenMatchRequest = {
        field,
        expected: "current-password",
      };
      return passwordFieldDiscovery.hasAutocompleteToken(
        currentPasswordTokenRequest,
      );
    }).length;
    const newPasswordFieldCount = passwordFields.filter((field) => {
      const newPasswordTokenRequest: AutocompleteTokenMatchRequest = {
        field,
        expected: "new-password",
      };
      return passwordFieldDiscovery.hasAutocompleteToken(
        newPasswordTokenRequest,
      );
    }).length;
    const forms = new Set<HTMLFormElement>();
    for (const field of [
      ...passwordFields,
      ...usernameFields,
      ...oneTimeCodeFields,
    ]) {
      if (field.form) forms.add(field.form);
    }
    return {
      passwordFieldCount: passwordFields.length,
      currentPasswordFieldCount,
      newPasswordFieldCount,
      genericPasswordFieldCount:
        passwordFields.length -
        currentPasswordFieldCount -
        newPasswordFieldCount,
      usernameFieldCount: usernameFields.length,
      oneTimeCodeFieldCount: oneTimeCodeFields.length,
      manualCheckpointPresent: pass.manualCheckpoint(root) === Checkpoint.Present,
      passkeyControlPresent: pass.passkeyCandidates(root).length > 0,
      formCount: forms.size,
      observedAt: Date.now(),
    };
  }

  summarizePasswordForms(): PasswordFormSummary {
    const request: PasswordFormSummaryRequest = {
      kind: PasswordFormQueryKind.Root,
      root: this.browser.document,
    };
    return this.summarizeRoot(request);
  }
}

import type {
  InviteGrant,
  InviteJoinStep,
  MessageKey,
  NookFailure,
  ProviderSwitchBack,
} from "$app-wasm";
import { browserLogRuntime } from "$lib/runtime/log";
import { OperationFailure } from "$lib/runtime/storage-failure";
import { I18N_KEYS } from "../../../generated/i18n-keys";

/** This attempt's grant contains the source of the credential, never the credential. */
export class InviteJoinDiagnostics {
  private static readonly log = browserLogRuntime.createLogger("invite-join");

  grant: InviteGrant = { kind: "undecided" };
  step: InviteJoinStep = { kind: "payloadDecryption" };

  static driveSignIn(failure: OperationFailure): MessageKey {
    const attempt = new InviteJoinDiagnostics();
    attempt.grant = {
      kind: "sharedSignIn",
      detail: { provider: "googleDrive", token: "freshSignIn" },
    };
    attempt.step = { kind: "providerGrant" };
    return attempt.record(failure);
  }

  record(failure: OperationFailure): MessageKey {
    const report = this.context(failure).report(
      I18N_KEYS.ProviderIdentitiesJoinFailed,
    );
    const warning: Parameters<
      typeof InviteJoinDiagnostics.log.warnWithContext
    >[0] = {
      message: "invite join failed",
      serializedContext: JSON.stringify(report),
    };
    InviteJoinDiagnostics.log.warnWithContext(warning);
    return report.messageKey;
  }

  private get switchBack(): ProviderSwitchBack {
    switch (this.step.kind) {
      case "providerCall":
      case "provider":
        return { kind: "unknown" };
      case "payloadDecryption":
      case "providerPlan":
      case "providerGrant":
      case "deviceIdentity":
      case "invitationBinding":
      case "providerSave":
      case "otherProvidersSave":
      case "inviteFollow":
        return { kind: "notRequired" };
    }
  }

  private context(failure: OperationFailure): OperationFailure {
    const source = failure.failure;
    // The engine already recorded its precise join step and rollback.
    switch (source.kind === "flow" && source.detail.kind === "inviteJoin") {
      case true:
        return failure;
      case false: {
        const flow: NookFailure = {
          kind: "flow",
          detail: {
            kind: "inviteJoin",
            detail: {
              grant: this.grant,
              step: this.step,
              switchBack: this.switchBack,
              source,
            },
          },
        };
        return new OperationFailure(flow);
      }
    }
  }
}

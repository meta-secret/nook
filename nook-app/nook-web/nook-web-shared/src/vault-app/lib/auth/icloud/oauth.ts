import { err, ok, type Result } from "neverthrow";
import { OAuthFailure, OAuthFailureKind } from "$lib/auth/oauth-failure";

/**
 * CloudKit JS web auth for iCloud shared-zone vault storage.
 *
 * Browser-only — no server, no client secret. After sign-in, the web auth
 * token is passed to wasm for CloudKit REST calls.
 */

import type { OAuthAccountIdentity } from "$lib/auth/providers";
import type { ICloudAccess, ICloudSignIn } from "$app-wasm";
import {
  default as initNookWasm,
  create_icloud_shared_storage_target,
  parse_icloud_shared_storage_target,
  type ICloudParticipantObservation,
  type ICloudShareObservation,
  type ICloudSharedTarget,
} from "$app-wasm";
import {
  ICLOUD_API_TOKEN,
  ICLOUD_CONTAINER_ID,
  ICLOUD_ENVIRONMENT,
} from "$lib/auth/icloud/config";
import {
  CloudKitButtonTheme,
  CloudKitParticipantStatus,
  CloudKitShareAccess,
  CloudKitSharePermission,
} from "$lib/auth/icloud/cloudkit-state";
import {
  CLOUDKIT_SIGN_IN_BUTTON_ID,
  CLOUDKIT_SIGN_OUT_BUTTON_ID,
  cloudKitAuthTokenStore,
  WebAuthTokenLookupKind,
  type CloudKitContainer,
  type CloudKitConfiguration,
  type CloudKitGlobal,
  type CloudKitRecordInfosResponse,
  type CloudKitAuthSetupOptions,
  type CloudKitDatabase,
  type CloudKitRecord,
  type CloudKitRecordFetchOptions,
  type CloudKitRecordSaveOptions,
  type CloudKitSharePresentationOptions,
  type CloudKitZoneID,
  cloudKitRuntime,
} from "$lib/auth/icloud/cloudkit-runtime";
import {
  CloudKitFailureDiagnostic,
  CloudKitSetupFailure,
  type ExpectedCloudKitSignInFailureCheck,
} from "$lib/auth/icloud/auth-errors";
import {
  CloudKitAuthSetupKind,
  CloudKitIdentityKind,
  CloudKitInitializationKind,
  CloudKitAccountPresentation,
  ICloudAccountNameKind,
  type CloudKitAuthSetup,
  type CloudKitIdentity,
  type CloudKitInitialization,
  type ICloudAccountName,
} from "$lib/auth/icloud/auth-state";
import {
  ICLOUD_SIGN_IN_TIMEOUT_MS,
  cloudKitSignInBrowser,
} from "$lib/auth/icloud/web-auth-wait";

export {
  ICloudAccountNameKind,
  type ICloudAccountName,
} from "$lib/auth/icloud/auth-state";

export { ICLOUD_SIGN_IN_TIMEOUT_MS } from "$lib/auth/icloud/web-auth-wait";

export type ICloudOAuthTokens = {
  accessToken: string;
  accountName: ICloudAccountName;
};

export type ICloudWebAuthTokenRequest = {
  readonly signInTimeoutMs: number;
  readonly clickSignInControl: boolean;
};

type CloudKitRecordPreviewRequest = {
  readonly container: CloudKitContainer;
  readonly shortGuid: string;
};

type CloudKitSignInRequest = {
  readonly container: CloudKitContainer;
  readonly timeoutMs: number;
  readonly clickSignInControl: boolean;
};

type CloudKitIdentityResult = Result<CloudKitIdentity, OAuthFailure>;

type CloudKitRecordLocation = {
  readonly zoneID: {
    readonly zoneName: string;
    readonly ownerRecordName: string;
  };
  readonly rootRecordName: string;
};

export type ICloudSharedStorageTarget = ICloudSharedTarget & {
  storageTargetId: string;
};

enum EncodedICloudSharedTargetKind {
  PlainShortGuid = "plain-short-guid",
  EncodedTarget = "encoded-target",
}

type EncodedICloudSharedTarget =
  | { kind: EncodedICloudSharedTargetKind.PlainShortGuid }
  | {
      kind: EncodedICloudSharedTargetKind.EncodedTarget;
      target: ICloudSharedTarget;
    };

enum CloudKitRecordPreviewKind {
  Unavailable = "unavailable",
  Available = "available",
}

type CloudKitRecordPreview =
  | { kind: CloudKitRecordPreviewKind.Unavailable }
  | {
      kind: CloudKitRecordPreviewKind.Available;
      response: CloudKitRecordInfosResponse;
    };

type ICloudShareLocation = {
  readonly container: CloudKitContainer;
  readonly target: ICloudSharedTarget;
};

type ICloudShareRecordRequest = {
  readonly database: CloudKitDatabase;
  readonly target: ICloudSharedTarget;
  readonly recordName: string;
};

type ICloudShareRoot = {
  readonly database: CloudKitDatabase;
  readonly root: CloudKitRecord;
};

type CloudKitRecordName = { readonly recordName: string };

export type ICloudShareManagementRequest = {
  readonly target: ICloudSharedTarget;
  readonly title: string;
};

export enum ICloudShareManagement {
  Presented = "presented",
}

enum CloudKitSignInResidency {
  Active = "active",
  Released = "released",
}
/** Owns CloudKit initialization, identity and each sign-in interaction. */
type AuthenticatedShareAcceptance = {
  readonly shareReference: string;
  readonly token: string;
  readonly current: () => boolean;
};

class ICloudOAuthSession {
  private cloudKitInitialization: CloudKitInitialization = {
    kind: CloudKitInitializationKind.NotStarted,
  };
  private cloudKitAuthSetup: CloudKitAuthSetup = {
    kind: CloudKitAuthSetupKind.NotStarted,
  };
  private cloudKitIdentity: CloudKitIdentity = {
    kind: CloudKitIdentityKind.SignedOut,
  };

  resetICloudAuthStateForTests(): void {
    this.cloudKitInitialization = {
      kind: CloudKitInitializationKind.NotStarted,
    };
    this.cloudKitAuthSetup = { kind: CloudKitAuthSetupKind.NotStarted };
    this.cloudKitIdentity = { kind: CloudKitIdentityKind.SignedOut };
    cloudKitRuntime.clearTokenListeners();
  }
  isICloudOAuthConfigured(): boolean {
    return Boolean(
      ICLOUD_CONTAINER_ID.trim() &&
      ICLOUD_API_TOKEN.trim() &&
      ICLOUD_CONTAINER_ID.startsWith("iCloud."),
    );
  }
  private hasCloudKitSignInControl(): boolean {
    return (
      "document" in globalThis &&
      Boolean(document.getElementById(CLOUDKIT_SIGN_IN_BUTTON_ID))
    );
  }
  private async fetchCurrentCloudKitIdentity(
    container: CloudKitContainer,
  ): Promise<Result<CloudKitIdentity, OAuthFailure>> {
    try {
      return ok(await container.fetchCurrentUserIdentity());
    } catch {
      return err(new OAuthFailure(OAuthFailureKind.CloudKitAuthentication));
    }
  }
  initICloudAuth(): Promise<Result<CloudKitGlobal, OAuthFailure>> {
    if (
      this.cloudKitInitialization.kind ===
      CloudKitInitializationKind.Initializing
    )
      return this.cloudKitInitialization.completion;
    const completion = this.initialize().then((result) => {
      if (result.isErr())
        this.cloudKitInitialization = {
          kind: CloudKitInitializationKind.NotStarted,
        };
      return result;
    });
    this.cloudKitInitialization = {
      kind: CloudKitInitializationKind.Initializing,
      completion,
    };
    return completion;
  }
  private async initialize(): Promise<Result<CloudKitGlobal, OAuthFailure>> {
    const loaded = await cloudKitRuntime.loadCloudKitScript();
    if (loaded.isErr()) return err(loaded.error);
    const configureArgs: CloudKitConfiguration = {
      containers: [
        {
          containerIdentifier: ICLOUD_CONTAINER_ID,
          environment: ICLOUD_ENVIRONMENT,
          apiTokenAuth: {
            apiToken: ICLOUD_API_TOKEN,
            persist: true,
            signInButton: {
              id: CLOUDKIT_SIGN_IN_BUTTON_ID,
              theme: CloudKitButtonTheme.Black,
            },
            signOutButton: {
              id: CLOUDKIT_SIGN_OUT_BUTTON_ID,
              theme: CloudKitButtonTheme.Black,
            },
          },
        },
      ],
      services: { authTokenStore: cloudKitAuthTokenStore },
    };
    try {
      loaded.value.configure(configureArgs);
      return ok(loaded.value);
    } catch {
      return err(new OAuthFailure(OAuthFailureKind.CloudKitAuthentication));
    }
  }
  private setUpCloudKitAuth(
    container: CloudKitContainer,
  ): Promise<Result<CloudKitIdentity, OAuthFailure>> {
    if (this.cloudKitAuthSetup.kind === CloudKitAuthSetupKind.Initializing)
      return this.cloudKitAuthSetup.completion;
    const completion = this.performAuthSetup(container);
    this.cloudKitAuthSetup = {
      kind: CloudKitAuthSetupKind.Initializing,
      completion,
    };
    return completion;
  }
  private async performAuthSetup(
    container: CloudKitContainer,
  ): Promise<Result<CloudKitIdentity, OAuthFailure>> {
    try {
      const options: CloudKitAuthSetupOptions = {
        grabAuthToken: true,
        persist: true,
      };
      const identity = await container.setUpAuth(options);
      this.cloudKitIdentity = identity;
      return ok(identity);
    } catch (error) {
      this.cloudKitIdentity = { kind: CloudKitIdentityKind.SignedOut };
      const failureCheck: ExpectedCloudKitSignInFailureCheck = {
        diagnostic: new CloudKitFailureDiagnostic(error),
        hasSignInControl: this.hasCloudKitSignInControl(),
      };
      if (new CloudKitSetupFailure(failureCheck).expected)
        return ok(this.cloudKitIdentity);
      this.cloudKitAuthSetup = { kind: CloudKitAuthSetupKind.NotStarted };
      return err(new OAuthFailure(OAuthFailureKind.CloudKitAuthentication));
    }
  }
  async prepareICloudSignInControl(): Promise<
    Result<CloudKitGlobal, OAuthFailure>
  > {
    const initialized = await this.initICloudAuth();
    if (initialized.isErr()) return err(initialized.error);
    const admitted = cloudKitRuntime.getDefaultCloudKitContainer();
    if (admitted.isErr()) return err(admitted.error);
    const token = cloudKitSignInBrowser.readStoredWebAuthToken();
    if (token.isErr()) return err(token.error);
    const mount = document.getElementById(CLOUDKIT_SIGN_IN_BUTTON_ID);
    const existing = mount?.querySelector(
      'button, [role="button"], iframe, a, .apple-auth-button',
    );
    if (
      this.cloudKitAuthSetup.kind === CloudKitAuthSetupKind.Initializing &&
      this.cloudKitIdentity.kind === CloudKitIdentityKind.SignedOut &&
      token.value.kind === WebAuthTokenLookupKind.Unavailable &&
      !existing
    )
      this.cloudKitAuthSetup = { kind: CloudKitAuthSetupKind.NotStarted };
    return (await this.setUpCloudKitAuth(admitted.value)).map(
      () => initialized.value,
    );
  }
  private clickCloudKitSignInButton(): Result<HTMLElement, OAuthFailure> {
    try {
      const mount = document.getElementById(CLOUDKIT_SIGN_IN_BUTTON_ID);
      const control = mount
        ? mount.querySelector<HTMLElement>(
            'button, [role="button"], iframe, a, .apple-auth-button',
          ) || mount
        : mount;
      if (!control)
        return err(new OAuthFailure(OAuthFailureKind.ControlUnavailable));
      control.click();
      return ok(control);
    } catch {
      return err(new OAuthFailure(OAuthFailureKind.ControlUnavailable));
    }
  }
  private requireStoredWebAuthToken(
    identity = this.cloudKitIdentity,
  ): Result<ICloudOAuthTokens, OAuthFailure> {
    const token = cloudKitSignInBrowser.readStoredWebAuthToken();
    if (token.isErr()) return err(token.error);
    if (token.value.kind === WebAuthTokenLookupKind.Unavailable)
      return err(new OAuthFailure(OAuthFailureKind.TokenUnavailable));
    const tokens: ICloudOAuthTokens = {
      accessToken: token.value.token,
      accountName: new CloudKitAccountPresentation(identity).name,
    };
    return ok(tokens);
  }
  private normalizedICloudShortGuid(
    value: string,
  ): Result<string, OAuthFailure> {
    const trimmed = value.trim();
    if (!trimmed)
      return err(new OAuthFailure(OAuthFailureKind.SharedLinkRequired));
    if (trimmed.startsWith("icloud-share-v1:")) {
      try {
        const target = parse_icloud_shared_storage_target(trimmed);
        if (target.shortGuid?.trim()) return ok(target.shortGuid.trim());
      } catch {
        return err(new OAuthFailure(OAuthFailureKind.SharedLinkRequired));
      }
    }
    try {
      const candidate = new URL(trimmed).pathname
        .split("/")
        .filter(Boolean)
        .at(-1);
      if (candidate) return ok(candidate);
    } catch {
      /* A raw short GUID is an admitted alternative to a URL. */
    }
    return ok(trimmed);
  }
  private requireCloudKitRecordInfo(
    response: CloudKitRecordInfosResponse,
  ): Result<CloudKitRecordLocation, OAuthFailure> {
    const info = response.results[0];
    const zoneID = info?.zoneID;
    const rootRecordName =
      info?.rootRecordName?.trim() || info?.rootRecord?.recordName?.trim();
    if (
      !zoneID?.zoneName?.trim() ||
      !zoneID.ownerRecordName?.trim() ||
      !rootRecordName
    )
      return err(new OAuthFailure(OAuthFailureKind.SharedLocationMissing));
    const location: CloudKitRecordLocation = {
      zoneID: {
        zoneName: zoneID.zoneName,
        ownerRecordName: zoneID.ownerRecordName,
      },
      rootRecordName,
    };
    return ok(location);
  }
  private async previewCloudKitRecord({
    container,
    shortGuid,
  }: CloudKitRecordPreviewRequest): Promise<
    Result<CloudKitRecordPreview, OAuthFailure>
  > {
    if (!container.fetchRecordInfos) {
      const preview: CloudKitRecordPreview = {
        kind: CloudKitRecordPreviewKind.Unavailable,
      };
      return ok(preview);
    }
    try {
      const preview: CloudKitRecordPreview = {
        kind: CloudKitRecordPreviewKind.Available,
        response: await container.fetchRecordInfos([shortGuid]),
      };
      return ok(preview);
    } catch {
      return err(new OAuthFailure(OAuthFailureKind.SharedConnection));
    }
  }
  private async sharedContainer(): Promise<
    Result<CloudKitContainer, OAuthFailure>
  > {
    const initialized = await this.initICloudAuth();
    if (initialized.isErr()) return err(initialized.error);
    try {
      await initNookWasm();
    } catch {
      return err(new OAuthFailure(OAuthFailureKind.InvalidConfiguration));
    }
    return cloudKitRuntime.getDefaultCloudKitContainer();
  }
  async createICloudSharedVault(
    title: string,
  ): Promise<Result<ICloudSharedStorageTarget, OAuthFailure>> {
    const admitted = await this.sharedContainer();
    if (admitted.isErr()) return err(admitted.error);
    const container = admitted.value;
    const setup =
      this.cloudKitIdentity.kind === CloudKitIdentityKind.SignedIn
        ? ok(this.cloudKitIdentity)
        : await this.setUpCloudKitAuth(container);
    if (setup.isErr()) return err(setup.error);
    const current =
      setup.value.kind === CloudKitIdentityKind.SignedIn
        ? setup
        : await this.fetchCurrentCloudKitIdentity(container);
    if (current.isErr()) return err(current.error);
    const ownerRecordNameValue =
      current.value.kind === CloudKitIdentityKind.SignedIn
        ? current.value.identity.userRecordName
        : false;
    const ownerRecordName =
      typeof ownerRecordNameValue === "string"
        ? ownerRecordNameValue.trim()
        : "";
    if (!ownerRecordName)
      return err(new OAuthFailure(OAuthFailureKind.SharedSignInRequired));
    const database = container.privateCloudDatabase;
    if (!database)
      return err(new OAuthFailure(OAuthFailureKind.SharedCreation));
    // Each remaining effect is the CloudKit SDK or Rust WASM API.
    try {
      const suffix = crypto.randomUUID();
      const zoneName = `nook-shared-${suffix}`;
      const rootRecordName = `nook-root-${suffix}`;
      const zones: CloudKitZoneID[] = [{ zoneName }];
      await database.saveRecordZones(zones);
      // The share's root is a NookLogEvent outside every log: its location
      // matches no vault or identity query.
      const record: CloudKitRecord = {
        recordType: "NookLogEvent",
        recordName: rootRecordName,
        createShortGUID: true,
        fields: { location: { value: "share-root" }, content: { value: "" } },
      };
      const saveOptions: CloudKitRecordSaveOptions = { zoneID: zoneName };
      const saved = await database.saveRecords(record, saveOptions);
      const root = saved.records[0];
      const shortGuid = root?.shortGUID?.trim();
      if (!root || !shortGuid)
        return err(new OAuthFailure(OAuthFailureKind.SharedIdentifierMissing));
      const shareOptions: CloudKitSharePresentationOptions = {
        record: root,
        zoneID: zoneName,
        shareTitle: title.trim() || "Nook",
        shareType: "com.meta-secret.nook.vault",
        supportedAccess: [CloudKitShareAccess.Private],
        supportedPermissions: [CloudKitSharePermission.ReadWrite],
      };
      await database.shareWithUI(shareOptions);
      const storageTarget: ICloudSharedStorageTarget = {
        role: "owner",
        zoneName,
        ownerRecordName,
        rootRecordName,
        shortGuid,
        storageTargetId: create_icloud_shared_storage_target(
          "owner",
          zoneName,
          ownerRecordName,
          rootRecordName,
          shortGuid,
        ),
      };
      return ok(storageTarget);
    } catch {
      return err(new OAuthFailure(OAuthFailureKind.SharedCreation));
    }
  }
  async acceptICloudSharedVault(
    request: string | AuthenticatedShareAcceptance,
  ): Promise<Result<ICloudSharedStorageTarget, OAuthFailure>> {
    const shareReference =
      typeof request === "string" ? request : request.shareReference;
    const current = () =>
      typeof request === "string" ||
      (request.current() && this.enrollmentTokenCurrent(request.token));
    const admitted = await this.sharedContainer();
    if (!current())
      return err(new OAuthFailure(OAuthFailureKind.SharedSignInRequired));
    if (admitted.isErr()) return err(admitted.error);
    const container = admitted.value;
    let encodedTarget: EncodedICloudSharedTarget = {
      kind: EncodedICloudSharedTargetKind.PlainShortGuid,
    };
    if (shareReference.trim().startsWith("icloud-share-v1:")) {
      try {
        encodedTarget = {
          kind: EncodedICloudSharedTargetKind.EncodedTarget,
          target: parse_icloud_shared_storage_target(shareReference.trim()),
        };
      } catch {
        return err(new OAuthFailure(OAuthFailureKind.SharedLinkRequired));
      }
    }
    const guid = this.normalizedICloudShortGuid(shareReference);
    if (guid.isErr()) return err(guid.error);
    const shortGuid = guid.value;
    const identity =
      typeof request === "string" &&
      this.cloudKitIdentity.kind === CloudKitIdentityKind.SignedIn
        ? ok(this.cloudKitIdentity)
        : await this.fetchCurrentCloudKitIdentity(container);
    if (!current())
      return err(new OAuthFailure(OAuthFailureKind.SharedSignInRequired));
    if (identity.isErr()) return err(identity.error);
    if (
      encodedTarget.kind === EncodedICloudSharedTargetKind.EncodedTarget &&
      identity.value.kind === CloudKitIdentityKind.SignedIn &&
      identity.value.identity.userRecordName?.trim() ===
        encodedTarget.target.ownerRecordName.trim()
    ) {
      try {
        const target = encodedTarget.target;
        const storageTarget: ICloudSharedStorageTarget = {
          ...target,
          role: "owner",
          storageTargetId: create_icloud_shared_storage_target(
            "owner",
            target.zoneName,
            target.ownerRecordName,
            target.rootRecordName,
            target.shortGuid,
          ),
        };
        return ok(storageTarget);
      } catch {
        return err(new OAuthFailure(OAuthFailureKind.SharedConnection));
      }
    }
    if (!container.acceptShares || !container.fetchRecordInfos)
      return err(new OAuthFailure(OAuthFailureKind.SharedConnection));
    const previewRequest: CloudKitRecordPreviewRequest = {
      container,
      shortGuid,
    };
    const preview = await this.previewCloudKitRecord(previewRequest);
    if (!current())
      return err(new OAuthFailure(OAuthFailureKind.SharedSignInRequired));
    if (preview.isErr()) return err(preview.error);
    let response: CloudKitRecordInfosResponse;
    if (
      preview.value.kind === CloudKitRecordPreviewKind.Available &&
      preview.value.response.results[0]?.participantStatus ===
        CloudKitParticipantStatus.Accepted
    )
      response = preview.value.response;
    else {
      try {
        response = await container.acceptShares([shortGuid]);
      } catch {
        return err(new OAuthFailure(OAuthFailureKind.SharedConnection));
      }
    }
    const info = this.requireCloudKitRecordInfo(response);
    if (info.isErr()) return err(info.error);
    const { zoneID, rootRecordName } = info.value;
    try {
      const storageTarget: ICloudSharedStorageTarget = {
        role: "participant",
        zoneName: zoneID.zoneName,
        ownerRecordName: zoneID.ownerRecordName,
        rootRecordName,
        shortGuid,
        storageTargetId: create_icloud_shared_storage_target(
          "participant",
          zoneID.zoneName,
          zoneID.ownerRecordName,
          rootRecordName,
          shortGuid,
        ),
      };
      return ok(storageTarget);
    } catch {
      return err(new OAuthFailure(OAuthFailureKind.SharedConnection));
    }
  }
  /** The database through which this account reaches the share's zone. */
  private shareDatabase({
    container,
    target,
  }: ICloudShareLocation): Result<CloudKitDatabase, OAuthFailure> {
    const database =
      target.role === "owner"
        ? container.privateCloudDatabase
        : container.sharedCloudDatabase;
    return database
      ? ok(database)
      : err(new OAuthFailure(OAuthFailureKind.SharedConnection));
  }
  private async fetchShareRecord({
    database,
    target,
    recordName,
  }: ICloudShareRecordRequest): Promise<Result<CloudKitRecord, OAuthFailure>> {
    const options: CloudKitRecordFetchOptions = {
      zoneID: {
        zoneName: target.zoneName,
        ownerRecordName: target.ownerRecordName,
      },
    };
    const reference: CloudKitRecordName = { recordName };
    try {
      const fetched = await database.fetchRecords([reference], options);
      const record = fetched.records[0];
      return record
        ? ok(record)
        : err(new OAuthFailure(OAuthFailureKind.SharedLocationMissing));
    } catch {
      return err(new OAuthFailure(OAuthFailureKind.SharedConnection));
    }
  }
  private async shareRoot(
    target: ICloudSharedTarget,
  ): Promise<Result<ICloudShareRoot, OAuthFailure>> {
    const admitted = await this.sharedContainer();
    if (admitted.isErr()) return err(admitted.error);
    const location: ICloudShareLocation = { container: admitted.value, target };
    const database = this.shareDatabase(location);
    if (database.isErr()) return err(database.error);
    const rootRequest: ICloudShareRecordRequest = {
      database: database.value,
      target,
      recordName: target.rootRecordName,
    };
    const root = await this.fetchShareRecord(rootRequest);
    if (root.isErr()) return err(root.error);
    const shareRoot: ICloudShareRoot = {
      database: database.value,
      root: root.value,
    };
    return ok(shareRoot);
  }
  /**
   * The share's participants as CloudKit reports them. Rust turns them into
   * the provider's authorized-account list.
   */
  async fetchShareParticipants(
    target: ICloudSharedTarget,
  ): Promise<Result<ICloudShareObservation, OAuthFailure>> {
    const shareRoot = await this.shareRoot(target);
    if (shareRoot.isErr()) return err(shareRoot.error);
    const shareName = shareRoot.value.root.share?.recordName?.trim();
    if (!shareName)
      return err(new OAuthFailure(OAuthFailureKind.SharedLocationMissing));
    const shareRequest: ICloudShareRecordRequest = {
      database: shareRoot.value.database,
      target,
      recordName: shareName,
    };
    const share = await this.fetchShareRecord(shareRequest);
    if (share.isErr()) return err(share.error);
    const participants = share.value.participants;
    if (!participants)
      return err(new OAuthFailure(OAuthFailureKind.SharedLocationMissing));
    const observation: ICloudShareObservation = {
      participants: participants.map(
        (participant): ICloudParticipantObservation => ({
          participantId: participant.participantId || "",
          type: participant.type || "",
          permission: participant.permission || "",
          acceptanceStatus: participant.acceptanceStatus || "",
          emailAddress:
            participant.userIdentity?.lookupInfo?.emailAddress || "",
        }),
      ),
    };
    return ok(observation);
  }
  /**
   * Apple's sharing sheet adds and removes the share's participants; CloudKit
   * JS has no call that invites an iCloud account by email directly.
   */
  async manageICloudShare({
    target,
    title,
  }: ICloudShareManagementRequest): Promise<
    Result<ICloudShareManagement, OAuthFailure>
  > {
    const shareRoot = await this.shareRoot(target);
    if (shareRoot.isErr()) return err(shareRoot.error);
    const shareOptions: CloudKitSharePresentationOptions = {
      record: shareRoot.value.root,
      zoneID: {
        zoneName: target.zoneName,
        ownerRecordName: target.ownerRecordName,
      },
      shareTitle: title.trim() || "Nook",
      shareType: "com.meta-secret.nook.vault",
      supportedAccess: [CloudKitShareAccess.Private],
      supportedPermissions: [CloudKitSharePermission.ReadWrite],
    };
    try {
      await shareRoot.value.database.shareWithUI(shareOptions);
      return ok(ICloudShareManagement.Presented);
    } catch {
      return err(new OAuthFailure(OAuthFailureKind.SharedConnection));
    }
  }
  private signInOutcome(
    outcome: CloudKitIdentityResult,
  ): CloudKitIdentityResult {
    if (outcome.isErr()) {
      this.cloudKitAuthSetup = { kind: CloudKitAuthSetupKind.NotStarted };
      this.cloudKitIdentity = { kind: CloudKitIdentityKind.SignedOut };
    }
    return outcome;
  }
  private async waitForCloudKitSignIn({
    container,
    timeoutMs,
    clickSignInControl,
  }: CloudKitSignInRequest): Promise<Result<CloudKitIdentity, OAuthFailure>> {
    if (clickSignInControl && cloudKitRuntime.isBraveBrowser()) {
      return this.signInOutcome(
        (
          await cloudKitSignInBrowser.requestDirectCloudKitWebAuthToken(
            timeoutMs,
          )
        ).map(() => this.cloudKitIdentity),
      );
    }
    const wait = clickSignInControl
      ? cloudKitSignInBrowser.startStoredWebAuthTokenWait(timeoutMs)
      : cloudKitSignInBrowser.startNativeCloudKitWebAuthTokenWait(timeoutMs);
    let residency = CloudKitSignInResidency.Active;
    let expectedFailure = false;
    const signIn = (async (): Promise<
      Result<CloudKitIdentity, OAuthFailure>
    > => {
      try {
        const userIdentity = await container.whenUserSignsIn();
        const identity: CloudKitIdentity = {
          kind: CloudKitIdentityKind.SignedIn,
          identity: userIdentity,
        };
        if (residency === CloudKitSignInResidency.Active)
          this.cloudKitIdentity = identity;
        return ok(identity);
      } catch (error) {
        const failureCheck: ExpectedCloudKitSignInFailureCheck = {
          diagnostic: new CloudKitFailureDiagnostic(error),
          hasSignInControl: this.hasCloudKitSignInControl(),
        };
        if (new CloudKitSetupFailure(failureCheck).expected) {
          expectedFailure = true;
          const signedOut: CloudKitIdentity = {
            kind: CloudKitIdentityKind.SignedOut,
          };
          return ok(signedOut);
        }
        return err(new OAuthFailure(OAuthFailureKind.CloudKitAuthentication));
      }
    })();
    try {
      if (clickSignInControl) {
        const clicked = this.clickCloudKitSignInButton();
        if (clicked.isErr()) return this.signInOutcome(err(clicked.error));
      }
      const first = await Promise.race([wait.completion, signIn]);
      if (first.isErr()) return this.signInOutcome(err(first.error));
      const immediate = cloudKitSignInBrowser.readStoredWebAuthToken();
      if (immediate.isErr()) return this.signInOutcome(err(immediate.error));
      if (immediate.value.kind === WebAuthTokenLookupKind.Available)
        return ok(this.cloudKitIdentity);
      if (expectedFailure && clickSignInControl) {
        wait.cancel();
        return this.signInOutcome(
          (
            await cloudKitSignInBrowser.requestDirectCloudKitWebAuthToken(
              timeoutMs,
            )
          ).map(() => this.cloudKitIdentity),
        );
      }
      return this.signInOutcome(
        (await wait.completion).map(() => this.cloudKitIdentity),
      );
    } finally {
      residency = CloudKitSignInResidency.Released;
      wait.cancel();
    }
  }
  async requestPreparedICloudWebAuthToken(
    request: ICloudWebAuthTokenRequest,
  ): Promise<Result<ICloudOAuthTokens, OAuthFailure>> {
    if (
      !window.CloudKit ||
      this.cloudKitAuthSetup.kind === CloudKitAuthSetupKind.NotStarted
    )
      return err(new OAuthFailure(OAuthFailureKind.ControlUnavailable));
    if (this.cloudKitIdentity.kind === CloudKitIdentityKind.SignedIn)
      return this.requireStoredWebAuthToken();
    const container = cloudKitRuntime.getDefaultCloudKitContainer();
    if (container.isErr()) return err(container.error);
    const signInRequest: CloudKitSignInRequest = {
      container: container.value,
      timeoutMs: request.signInTimeoutMs,
      clickSignInControl: request.clickSignInControl,
    };
    const identity = await this.waitForCloudKitSignIn(signInRequest);
    return identity.andThen((value) => this.requireStoredWebAuthToken(value));
  }
  async requestICloudWebAuthToken(
    request: ICloudWebAuthTokenRequest,
  ): Promise<Result<ICloudOAuthTokens, OAuthFailure>> {
    const initialized = await this.initICloudAuth();
    if (initialized.isErr()) return err(initialized.error);
    const container = cloudKitRuntime.getDefaultCloudKitContainer();
    if (container.isErr()) return err(container.error);
    const identity = await this.setUpCloudKitAuth(container.value);
    if (identity.isErr()) return err(identity.error);
    const stored = cloudKitSignInBrowser.readStoredWebAuthToken();
    if (stored.isErr()) return err(stored.error);
    if (
      identity.value.kind === CloudKitIdentityKind.SignedOut &&
      stored.value.kind === WebAuthTokenLookupKind.Unavailable
    ) {
      const signInRequest: CloudKitSignInRequest = {
        container: container.value,
        timeoutMs: request.signInTimeoutMs,
        clickSignInControl: request.clickSignInControl,
      };
      const signedIn = await this.waitForCloudKitSignIn(signInRequest);
      if (signedIn.isErr()) return err(signedIn.error);
    }
    return this.requireStoredWebAuthToken();
  }
  /** The iCloud access a web-auth answer grants, as Rust's sign-in DTO. */
  iCloudAccess(tokens: ICloudOAuthTokens): ICloudAccess {
    return {
      webAuthToken: tokens.accessToken,
      account: ICloudOAuthSession.account(tokens.accountName),
    };
  }

  private static account(name: ICloudAccountName): OAuthAccountIdentity {
    switch (name.kind) {
      case ICloudAccountNameKind.Available:
        return { state: "email", email: name.value };
      case ICloudAccountNameKind.Unavailable:
        return { state: "unknown" };
    }
  }

  enrollmentTokenCurrent(expected: string): boolean {
    const token = cloudKitSignInBrowser.readStoredWebAuthToken();
    return (
      token.isOk() &&
      token.value.kind === WebAuthTokenLookupKind.Available &&
      token.value.token === expected
    );
  }

  /** Only the email Apple supplies for its currently authenticated user can
   * identify a named invite recipient; saved labels can be display names. */
  async currentEnrollmentAccess(): Promise<Result<ICloudAccess, OAuthFailure>> {
    const initialized = await this.initICloudAuth();
    if (initialized.isErr()) return err(initialized.error);
    const container = cloudKitRuntime.getDefaultCloudKitContainer();
    if (container.isErr()) return err(container.error);
    const token = cloudKitSignInBrowser.readStoredWebAuthToken();
    if (token.isErr()) return err(token.error);
    if (token.value.kind === WebAuthTokenLookupKind.Unavailable) {
      return err(new OAuthFailure(OAuthFailureKind.SharedSignInRequired));
    }
    const session = await this.fetchCurrentCloudKitIdentity(container.value);
    if (session.isErr()) return err(session.error);
    if (session.value.kind !== CloudKitIdentityKind.SignedIn) {
      return err(new OAuthFailure(OAuthFailureKind.SharedSignInRequired));
    }
    if (!this.enrollmentTokenCurrent(token.value.token))
      return err(new OAuthFailure(OAuthFailureKind.SharedSignInRequired));
    const email = session.value.identity.lookupInfo?.emailAddress?.trim();
    const access: ICloudAccess = {
      webAuthToken: token.value.token,
      account: email ? { state: "email", email } : { state: "unknown" },
    };
    return ok(access);
  }

  /** The draft's iCloud access, or a web-auth token requested now. */
  async ensureICloudAccess(
    signIn: ICloudSignIn,
  ): Promise<Result<ICloudAccess, OAuthFailure>> {
    switch (signIn.state) {
      case "signedIn":
        return ok(signIn.value);
      case "awaitingSignIn":
        return this.requestICloudAccess();
    }
  }

  private async requestICloudAccess(): Promise<
    Result<ICloudAccess, OAuthFailure>
  > {
    const tokenRequest: ICloudWebAuthTokenRequest = {
      signInTimeoutMs: ICLOUD_SIGN_IN_TIMEOUT_MS,
      clickSignInControl: true,
    };
    const refreshed = await this.requestICloudWebAuthToken(tokenRequest);
    return refreshed.map((tokens) => this.iCloudAccess(tokens));
  }
}
export const iCloudOAuthSession = new ICloudOAuthSession();

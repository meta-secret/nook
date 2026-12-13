import { err, ok, type Result } from "neverthrow";
import { Effect, Schema } from "effect";
import { OAuthFailure, OAuthFailureKind } from "$lib/auth/oauth-failure";
import {
  ICLOUD_API_TOKEN,
  ICLOUD_CONTAINER_ID,
  ICLOUD_ENVIRONMENT,
} from "$lib/auth/icloud/config";

import {
  CloudKitButtonTheme,
  CloudKitEnvironment,
  CloudKitParticipantStatus,
  CloudKitShareAccess,
  CloudKitSharePermission,
} from "$lib/auth/icloud/cloudkit-state";

import {
  CloudKitIdentityKind,
  type CloudKitIdentity,
} from "$lib/auth/icloud/auth-state";

const CLOUDKIT_SCRIPT_URL = "https://cdn.apple-cloudkit.com/ck/2/cloudkit.js";

export const CLOUDKIT_SIGN_IN_BUTTON_ID = "apple-sign-in-button";

const CLOUDKIT_SIGN_OUT_BUTTON_ID = "apple-sign-out-button";

enum CloudKitElementLookupKind {
  Missing = "missing",
  Found = "found",
}

type CloudKitElementLookup =
  | { kind: CloudKitElementLookupKind.Missing }
  | { kind: CloudKitElementLookupKind.Found; element: HTMLElement };

type CloudKitElementDiagnostics = {
  present: boolean;
  tag?: string;
  id?: string;
  className?: string;
  role?: string;
  childElementCount?: number;
  textLength?: number;
};

export type CloudKitUserIdentity = {
  userRecordName?: string;
  nameComponents?: { givenName?: string; familyName?: string };
  lookupInfo?: { emailAddress?: string };
};

export type CloudKitZoneID = {
  zoneName: string;
  ownerRecordName?: string;
};

type CloudKitRecordAsset = {
  downloadURL?: string;
  fileChecksum?: string;
  size?: number;
};

type CloudKitRecordReference = {
  recordName: string;
  action?: CloudKitRecordReferenceAction;
};

enum CloudKitRecordReferenceAction {
  DeleteSelf = "DELETE_SELF",
  None = "NONE",
}

type CloudKitRecordFieldValue =
  | string
  | number
  | boolean
  | Date
  | ArrayBuffer
  | CloudKitRecordAsset
  | CloudKitRecordReference;

export type CloudKitRecord = {
  recordType: string;
  recordName: string;
  recordChangeTag?: string;
  createShortGUID?: boolean;
  shortGUID?: string;
  fields?: Record<string, { value: CloudKitRecordFieldValue }>;
  /** Set on a shared root record: the share record that lists participants. */
  share?: CloudKitRecordReference;
  /** Set on a `cloudkit.share` record. */
  participants?: CloudKitShareParticipant[];
};

export type CloudKitShareParticipant = {
  participantId?: string;
  type?: string;
  permission?: string;
  acceptanceStatus?: string;
  userIdentity?: CloudKitUserIdentity;
};

export type CloudKitRecordFetchOptions = { zoneID: CloudKitZoneID };

type CloudKitRecordFetchInput = readonly [
  records: readonly { recordName: string }[],
  options: CloudKitRecordFetchOptions,
];

export type CloudKitRecordsResponse = {
  records: CloudKitRecord[];
};

export type CloudKitRecordInfo = {
  zoneID?: CloudKitZoneID;
  rootRecordName?: string;
  rootRecord?: CloudKitRecord;
  participantStatus?: CloudKitParticipantStatus;
};

export type CloudKitRecordInfosResponse = {
  results: CloudKitRecordInfo[];
};

type CloudKitRecordZones = CloudKitZoneID[];

type CloudKitRecordBatch = CloudKitRecord | CloudKitRecord[];

type CloudKitShareAccessOptions = CloudKitShareAccess[];

type CloudKitSharePermissionOptions = CloudKitSharePermission[];

type CloudKitShortIdentifiers = string[];

export type CloudKitRecordSaveOptions = { zoneID: string | CloudKitZoneID };

type CloudKitRecordSaveInput = readonly [
  records: CloudKitRecordBatch,
  options: CloudKitRecordSaveOptions,
];

export type CloudKitSharePresentationOptions = {
  record: CloudKitRecord;
  zoneID: string | CloudKitZoneID;
  shareTitle: string;
  shareType: string;
  supportedAccess: CloudKitShareAccessOptions;
  supportedPermissions: CloudKitSharePermissionOptions;
};

export type CloudKitDatabase = {
  saveRecordZones: (zones: CloudKitRecordZones) => Promise<void>;
  saveRecords: (
    ...input: CloudKitRecordSaveInput
  ) => Promise<CloudKitRecordsResponse>;
  shareWithUI: (options: CloudKitSharePresentationOptions) => Promise<void>;
  fetchRecords: (
    ...input: CloudKitRecordFetchInput
  ) => Promise<CloudKitRecordsResponse>;
};

export type CloudKitAuthError = {
  _reason?: string;
  code?: string | number;
  errorCode?: string | number;
  message?: string;
  name?: string;
  reason?: string;
  redirectURL?: string;
  serverErrorCode?: string | number;
  status?: string | number;
  statusCode?: string | number;
  statusText?: string;
  uuid?: string;
};

export type CloudKitAuthErrorDetails = {
  code?: string;
  message?: string;
  redirectURLPresent?: boolean;
  redirectURLOrigin?: string;
  redirectURLPathname?: string;
  reason?: string;
  status?: number;
  statusText?: string;
  uuidPresent?: boolean;
};
export type CloudKitAuthSetupOptions = {
  grabAuthToken: boolean;
  persist: boolean;
};

export type CloudKitContainer = {
  setUpAuth: (options: CloudKitAuthSetupOptions) => Promise<CloudKitIdentity>;
  whenUserSignsIn: () => Promise<CloudKitUserIdentity>;
  fetchCurrentUserIdentity: () => Promise<CloudKitIdentity>;
  acceptShares?: (
    shortGUIDs: CloudKitShortIdentifiers,
  ) => Promise<CloudKitRecordInfosResponse>;
  fetchRecordInfos?: (
    shortGUIDs: CloudKitShortIdentifiers,
  ) => Promise<CloudKitRecordInfosResponse>;
  privateCloudDatabase?: CloudKitDatabase;
  sharedCloudDatabase?: CloudKitDatabase;
};

type ExternalCloudKitAuthSetupOptions = {
  grabAuthToken?: boolean;
  persist?: boolean;
};

type ExternalCloudKitContainer = Omit<
  CloudKitContainer,
  "setUpAuth" | "fetchCurrentUserIdentity"
> & {
  setUpAuth: (
    options?: ExternalCloudKitAuthSetupOptions,
  ) => Promise<CloudKitUserIdentity>;
  fetchCurrentUserIdentity?: () => Promise<CloudKitUserIdentity>;
};

type CloudKitTokenWriteInput = readonly [
  containerIdentifier: string,
  authToken: string,
];

type CloudKitAuthTokenStore = {
  putToken: (...input: CloudKitTokenWriteInput) => void;
  // CloudKit JS owns absent-token handling at this opaque host callback edge.
  getToken: (containerIdentifier: string) => unknown;
};

type CloudKitConfiguration = {
  containers: Array<{
    containerIdentifier: string;
    environment: CloudKitEnvironment;
    apiTokenAuth: {
      apiToken: string;
      persist: boolean;
      signInButton: {
        id: string;
        theme?: CloudKitButtonTheme;
      };
      signOutButton: {
        id: string;
        theme?: CloudKitButtonTheme;
      };
    };
  }>;
  services?: {
    authTokenStore?: CloudKitAuthTokenStore;
  };
};

export type CloudKitGlobal = {
  configure: (config: CloudKitConfiguration) => void;
  getDefaultContainer: () => ExternalCloudKitContainer;
};

export enum WebAuthTokenLookupKind {
  Unavailable = "unavailable",
  Available = "available",
}

export type WebAuthTokenLookup =
  | { kind: WebAuthTokenLookupKind.Unavailable }
  | { kind: WebAuthTokenLookupKind.Available; token: string };

declare global {
  interface Window {
    CloudKit?: CloudKitGlobal;
  }
}

export enum CloudKitUserIdentityDecodeFailureKind {
  Invalid = "invalid-cloudkit-user-identity",
}

export type CloudKitUserIdentityDecodeFailure = {
  readonly kind: CloudKitUserIdentityDecodeFailureKind.Invalid;
  readonly cause: Schema.SchemaError;
};

export class CloudKitUserIdentityDecoder {
  private constructor() {}

  static decode(
    value: unknown,
  ): Effect.Effect<CloudKitUserIdentity, CloudKitUserIdentityDecodeFailure> {
    return Schema.decodeUnknownEffect(CloudKitUserIdentitySchema)(value).pipe(
      Effect.mapError((cause) => {
        const failure: CloudKitUserIdentityDecodeFailure = {
          kind: CloudKitUserIdentityDecodeFailureKind.Invalid,
          cause,
        };
        return failure;
      }),
    );
  }
}

const CloudKitGivenNameSchema = Schema.optionalKey(Schema.String);
const CloudKitFamilyNameSchema = Schema.optionalKey(Schema.String);
type CloudKitNameComponentFields = {
  readonly givenName: typeof CloudKitGivenNameSchema;
  readonly familyName: typeof CloudKitFamilyNameSchema;
};
const cloudKitNameComponentFields: CloudKitNameComponentFields = {
  givenName: CloudKitGivenNameSchema,
  familyName: CloudKitFamilyNameSchema,
};
const CloudKitNameComponentsSchema = Schema.Struct(cloudKitNameComponentFields);
const CloudKitEmailAddressSchema = Schema.optionalKey(Schema.String);
type CloudKitLookupInfoFields = {
  readonly emailAddress: typeof CloudKitEmailAddressSchema;
};
const cloudKitLookupInfoFields: CloudKitLookupInfoFields = {
  emailAddress: CloudKitEmailAddressSchema,
};
const CloudKitLookupInfoSchema = Schema.Struct(cloudKitLookupInfoFields);
const CloudKitUserRecordNameSchema = Schema.optionalKey(Schema.String);
const CloudKitNameComponentsOptionalSchema = Schema.optionalKey(
  CloudKitNameComponentsSchema,
);
const CloudKitLookupInfoOptionalSchema = Schema.optionalKey(
  CloudKitLookupInfoSchema,
);
type CloudKitUserIdentityFields = {
  readonly userRecordName: typeof CloudKitUserRecordNameSchema;
  readonly nameComponents: typeof CloudKitNameComponentsOptionalSchema;
  readonly lookupInfo: typeof CloudKitLookupInfoOptionalSchema;
};
const cloudKitUserIdentityFields: CloudKitUserIdentityFields = {
  userRecordName: CloudKitUserRecordNameSchema,
  nameComponents: CloudKitNameComponentsOptionalSchema,
  lookupInfo: CloudKitLookupInfoOptionalSchema,
};
const CloudKitUserIdentitySchema = Schema.Struct(cloudKitUserIdentityFields);

type CloudKitWebAuthTokenResult = Result<string, OAuthFailure>;
type CloudKitWebAuthTokenListener = (
  tokenResult: CloudKitWebAuthTokenResult,
) => void;

export enum CloudKitHandoffStatus {
  Released = "released",
  Active = "active",
}

/** CloudKit JS invokes this custom token store with persist enabled. Only the
 * current control or sign-in request may hold a token between callbacks. */
class CloudKitTokenHandoff implements CloudKitAuthTokenStore {
  private lifecycle = CloudKitHandoffStatus.Released;

  get status(): CloudKitHandoffStatus {
    return this.lifecycle;
  }
  #token: WebAuthTokenLookup = { kind: WebAuthTokenLookupKind.Unavailable };
  private readonly listeners = new Set<CloudKitWebAuthTokenListener>();

  begin(): void {
    this.lifecycle = CloudKitHandoffStatus.Active;
    window.addEventListener("pagehide", this.release);
  }

  readonly release = (): void => {
    this.lifecycle = CloudKitHandoffStatus.Released;
    this.#token = { kind: WebAuthTokenLookupKind.Unavailable };
    window.removeEventListener("pagehide", this.release);
    for (const listener of this.listeners)
      listener(err(new OAuthFailure(OAuthFailureKind.Cancelled)));
    this.listeners.clear();
  };

  addTokenListener(listener: CloudKitWebAuthTokenListener): void {
    switch (this.status) {
      case CloudKitHandoffStatus.Released:
        listener(err(new OAuthFailure(OAuthFailureKind.Cancelled)));
        return;
      case CloudKitHandoffStatus.Active:
        this.listeners.add(listener);
    }
  }

  removeTokenListener(listener: CloudKitWebAuthTokenListener): void {
    this.listeners.delete(listener);
  }

  get current(): WebAuthTokenLookup {
    return this.#token;
  }

  readonly putToken = (...input: CloudKitTokenWriteInput): void => {
    const [containerIdentifier, authToken] = input;
    switch (containerIdentifier) {
      case ICLOUD_CONTAINER_ID:
        this.receive(this.normalizeWebAuthToken(authToken));
    }
  };

  readonly getToken = (containerIdentifier: string): unknown => {
    switch (containerIdentifier) {
      case ICLOUD_CONTAINER_ID:
        switch (this.#token.kind) {
          case WebAuthTokenLookupKind.Available:
            return this.#token.token;
          case WebAuthTokenLookupKind.Unavailable:
            return;
        }
      default:
        return;
    }
  };

  receive(token: WebAuthTokenLookup): void {
    switch (this.status) {
      case CloudKitHandoffStatus.Released:
        return;
      case CloudKitHandoffStatus.Active:
        this.#token = token;
    }
    switch (token.kind) {
      case WebAuthTokenLookupKind.Unavailable:
        return;
      case WebAuthTokenLookupKind.Available:
        for (const listener of this.listeners) listener(ok(token.token));
    }
  }

  private normalizeWebAuthToken(stored: unknown): WebAuthTokenLookup {
    if (typeof stored === "string" && stored.trim()) {
      return {
        kind: WebAuthTokenLookupKind.Available,
        token: stored.trim(),
      };
    }
    if (stored && typeof stored === "object") {
      for (const key of [
        "token",
        "ckWebAuthToken",
        "webAuthToken",
        "authToken",
        "value",
      ]) {
        const candidate =
          key === "token" && "token" in stored
            ? stored.token
            : key === "ckWebAuthToken" && "ckWebAuthToken" in stored
              ? stored.ckWebAuthToken
              : key === "webAuthToken" && "webAuthToken" in stored
                ? stored.webAuthToken
                : key === "authToken" && "authToken" in stored
                  ? stored.authToken
                  : key === "value" && "value" in stored
                    ? stored.value
                    : false;
        if (typeof candidate === "string" && candidate.trim()) {
          return {
            kind: WebAuthTokenLookupKind.Available,
            token: candidate.trim(),
          };
        }
      }
    }
    return { kind: WebAuthTokenLookupKind.Unavailable };
  }
}

/** Owns the browser runtime resources shared by these interactions. */
class CloudKitRuntime {
  private tokenHandoff = new CloudKitTokenHandoff();
  private readonly configuredMounts = new WeakSet<HTMLElement>();

  get handoff(): CloudKitTokenHandoff {
    return this.tokenHandoff;
  }

  releaseSignIn(): void {
    this.handoff.release();
    this.tokenHandoff = new CloudKitTokenHandoff();
  }

  private cloudKitIdentityFromTransport(value: unknown): CloudKitIdentity {
    const decoded = Effect.runSync(
      Effect.result(CloudKitUserIdentityDecoder.decode(value)),
    );
    return decoded._tag === "Success"
      ? { kind: CloudKitIdentityKind.SignedIn, identity: decoded.success }
      : { kind: CloudKitIdentityKind.SignedOut };
  }

  getDefaultCloudKitContainer(): Result<CloudKitContainer, OAuthFailure> {
    if (!window.CloudKit)
      return err(new OAuthFailure(OAuthFailureKind.CloudKitUnavailable));
    try {
      const external = window.CloudKit.getDefaultContainer();
      const container: CloudKitContainer = {
        ...external,
        setUpAuth: async (options: CloudKitAuthSetupOptions) =>
          this.cloudKitIdentityFromTransport(await external.setUpAuth(options)),
        fetchCurrentUserIdentity: async () => {
          if (!external.fetchCurrentUserIdentity)
            return { kind: CloudKitIdentityKind.SignedOut };
          return this.cloudKitIdentityFromTransport(
            await external.fetchCurrentUserIdentity(),
          );
        },
      };
      return ok(container);
    } catch {
      return err(new OAuthFailure(OAuthFailureKind.CloudKitUnavailable));
    }
  }

  tokenDiagnostics(token: WebAuthTokenLookup): {
    present: boolean;
    length: number;
  } {
    return {
      present: token.kind === WebAuthTokenLookupKind.Available,
      length:
        token.kind === WebAuthTokenLookupKind.Available
          ? token.token.length
          : 0,
    };
  }

  sanitizedURLDiagnostics(url: unknown): {
    present: boolean;
    origin?: string;
    pathname?: string;
  } {
    if (typeof url !== "string" || !url) {
      return { present: false };
    }
    try {
      const parsed = new URL(url);
      return {
        present: true,
        origin: parsed.origin,
        pathname: parsed.pathname,
      };
    } catch {
      return { present: true };
    }
  }

  currentBrowserDiagnostics(): {
    origin: string;
    hostname: string;
    pathname: string;
    protocol: string;
    isBrave: boolean;
    isSecureContext: boolean;
    topLevel: boolean;
    visibilityState: DocumentVisibilityState;
    userAgent: string;
    cookieNames: string[];
  } {
    return {
      origin: window.location.origin,
      hostname: window.location.hostname,
      pathname: window.location.pathname,
      protocol: window.location.protocol,
      isBrave: this.isBraveBrowser(),
      isSecureContext: window.isSecureContext,
      topLevel: window.top === window.self,
      visibilityState: document.visibilityState,
      userAgent: navigator.userAgent,
      cookieNames: document.cookie
        .split(";")
        .map((part) => {
          const [name = ""] = part.trim().split("=");
          return name;
        })
        .filter(Boolean),
    };
  }

  isBraveBrowser(): boolean {
    return Boolean(
      (
        navigator as Navigator & {
          brave?: { readonly isBrave?: () => Promise<boolean> };
        }
      ).brave,
    );
  }

  private prepareControlMount(id: string): void {
    const mount = this.cloudKitElementById(id);
    if (mount.kind === CloudKitElementLookupKind.Missing) return;
    const { element } = mount;
    // CloudKit appends its controls. A retry can reuse the same mount with a
    // fresh token handoff, so detach the previous controls before configuring.
    if (this.configuredMounts.has(element)) element.replaceChildren();
    this.configuredMounts.add(element);
  }

  async initialize(): Promise<Result<CloudKitGlobal, OAuthFailure>> {
    const handoff = this.handoff;
    const loaded = await this.loadCloudKitScript();
    switch (this.handoff) {
      case handoff:
        break;
      default:
        return err(new OAuthFailure(OAuthFailureKind.Cancelled));
    }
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
      services: {
        authTokenStore: {
          putToken: handoff.putToken,
          getToken: handoff.getToken,
        },
      },
    };
    try {
      this.prepareControlMount(CLOUDKIT_SIGN_IN_BUTTON_ID);
      this.prepareControlMount(CLOUDKIT_SIGN_OUT_BUTTON_ID);
      loaded.value.configure(configureArgs);
      return ok(loaded.value);
    } catch {
      return err(new OAuthFailure(OAuthFailureKind.CloudKitAuthentication));
    }
  }

  iCloudConfigDiagnostics(): {
    container: string;
    environment: typeof ICLOUD_ENVIRONMENT;
    apiTokenConfigured: boolean;
    apiTokenLength: number;
  } {
    return {
      container: ICLOUD_CONTAINER_ID,
      environment: ICLOUD_ENVIRONMENT,
      apiTokenConfigured: Boolean(ICLOUD_API_TOKEN.trim()),
      apiTokenLength: ICLOUD_API_TOKEN.trim().length,
    };
  }

  private elementDiagnostics(
    lookup: CloudKitElementLookup,
  ): CloudKitElementDiagnostics {
    if (lookup.kind === CloudKitElementLookupKind.Missing) {
      return { present: false };
    }
    const { element } = lookup;
    const role = element.getAttribute("role");
    return {
      present: true,
      tag: element.tagName,
      ...(element.id ? { id: element.id } : {}),
      ...(typeof element.className === "string" && element.className
        ? { className: element.className }
        : {}),
      ...(role ? { role } : {}),
      childElementCount: element.childElementCount,
      textLength: ((v) => (v ? v : 0))(element.textContent?.trim().length),
    };
  }

  private cloudKitElementById(id: string): CloudKitElementLookup {
    if (!("document" in globalThis)) {
      return { kind: CloudKitElementLookupKind.Missing };
    }
    const element = document.getElementById(id);
    return element
      ? { kind: CloudKitElementLookupKind.Found, element }
      : { kind: CloudKitElementLookupKind.Missing };
  }

  cloudKitSignInControlDiagnostics(): {
    mount: CloudKitElementDiagnostics;
    control: CloudKitElementDiagnostics;
    signOutMount: CloudKitElementDiagnostics;
  } {
    const mount = this.cloudKitElementById(CLOUDKIT_SIGN_IN_BUTTON_ID);
    const control: CloudKitElementLookup =
      mount.kind === CloudKitElementLookupKind.Found
        ? this.cloudKitSignInControl(mount.element)
        : { kind: CloudKitElementLookupKind.Missing };
    const signOutMount = this.cloudKitElementById(CLOUDKIT_SIGN_OUT_BUTTON_ID);
    return {
      mount: this.elementDiagnostics(mount),
      control: this.elementDiagnostics(control),
      signOutMount: this.elementDiagnostics(signOutMount),
    };
  }

  private cloudKitSignInControl(mount: HTMLElement): CloudKitElementLookup {
    const control = mount.querySelector<HTMLElement>(
      'button, [role="button"], iframe, a, .apple-auth-button',
    );
    return control
      ? { kind: CloudKitElementLookupKind.Found, element: control }
      : { kind: CloudKitElementLookupKind.Missing };
  }

  private loadedCloudKitApi(): Result<CloudKitGlobal, OAuthFailure> {
    const cloudKit = window.CloudKit;
    return cloudKit
      ? ok(cloudKit)
      : err(new OAuthFailure(OAuthFailureKind.CloudKitUnavailable));
  }

  loadCloudKitScript(): Promise<Result<CloudKitGlobal, OAuthFailure>> {
    return new Promise((resolve) => {
      try {
        const cloudKit = window.CloudKit;
        if (cloudKit) {
          resolve(ok(cloudKit));
          return;
        }
        const failed = () => {
          document
            .querySelector(`script[src="${CLOUDKIT_SCRIPT_URL}"]`)
            ?.remove();
          resolve(err(new OAuthFailure(OAuthFailureKind.CloudKitScript)));
        };
        const loaded = () => {
          if (!window.CloudKit) return failed();
          resolve(this.loadedCloudKitApi());
        };
        const existing = document.querySelector(
          `script[src="${CLOUDKIT_SCRIPT_URL}"]`,
        );
        if (existing) {
          const oneTimeListenerOptions: AddEventListenerOptions = {
            once: true,
          };
          existing.addEventListener("load", loaded, oneTimeListenerOptions);
          existing.addEventListener("error", failed, oneTimeListenerOptions);
          return;
        }
        const script = document.createElement("script");
        script.src = CLOUDKIT_SCRIPT_URL;
        script.async = true;
        script.defer = true;
        script.onload = loaded;
        script.onerror = failed;
        document.head.appendChild(script);
      } catch {
        resolve(err(new OAuthFailure(OAuthFailureKind.CloudKitScript)));
      }
    });
  }
}

export const cloudKitRuntime = new CloudKitRuntime();

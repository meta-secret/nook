import { Effect, Schema } from "effect";

import {
  RuntimeMessageDecodeFailure,
  RuntimeMessageDecodeFailureKind,
} from "./runtime-message-decode-failure";

export enum OpenCompanionLauncherMessageType {
  NookOpenCompanionLauncher = "nook:open-companion-launcher",
}

export enum OpenCompanionLauncherIntent {
  Default = "default",
  Pair = "pair",
  PilotAuth = "pilot-auth",
  BitwardenImport = "bitwarden-import",
  ProtonPassImport = "proton-pass-import",
}

export type DirectImportIntent =
  | OpenCompanionLauncherIntent.BitwardenImport
  | OpenCompanionLauncherIntent.ProtonPassImport;

type NormalizedCompanionLauncherPayload = {
  readonly intent:
    | OpenCompanionLauncherIntent.Pair
    | OpenCompanionLauncherIntent.PilotAuth
    | DirectImportIntent;
};

/** Structural browser wire value; validation requires no instance methods or runtime state. */
export class OpenCompanionLauncherMessage {
  private constructor() {}
  declare readonly type: OpenCompanionLauncherMessageType.NookOpenCompanionLauncher;
  declare readonly payload?: NormalizedCompanionLauncherPayload;
  static decode<WireMessage>(
    message: WireMessage,
  ): Effect.Effect<
    NormalizedOpenCompanionLauncherMessage,
    RuntimeMessageDecodeFailure
  > {
    return NormalizedOpenCompanionLauncherMessage.decode(message);
  }
}

/** Structural browser wire value; validation requires no instance methods or runtime state. */
export class NormalizedOpenCompanionLauncherMessage {
  private constructor() {}
  declare readonly type: OpenCompanionLauncherMessageType.NookOpenCompanionLauncher;
  declare readonly intent: OpenCompanionLauncherIntent;

  static decode<WireMessage>(
    message: WireMessage,
  ): Effect.Effect<
    NormalizedOpenCompanionLauncherMessage,
    RuntimeMessageDecodeFailure
  > {
    return Schema.decodeUnknownEffect(
      NormalizedOpenCompanionLauncherMessageSchema,
    )(message).pipe(
      Effect.mapError((cause) => {
        const failureRequest: Parameters<
          typeof RuntimeMessageDecodeFailure.fromParseError
        >[0] = {
          kind: RuntimeMessageDecodeFailureKind.OpenCompanionLauncher,
          cause,
        };
        return RuntimeMessageDecodeFailure.fromParseError(failureRequest);
      }),
      Effect.map(({ type, payload }) => {
        switch (typeof payload) {
          case "undefined":
            return {
              type,
              intent: OpenCompanionLauncherIntent.Default,
            };
          case "object":
            return {
              type,
              intent: NormalizedOpenCompanionLauncherMessage.intent(payload),
            };
          case "string":
          case "number":
          case "bigint":
          case "boolean":
          case "symbol":
          case "function":
            throw new Error("validated launcher payload has an invalid type");
        }
      }),
    );
  }

  static intent(
    payload: NormalizedCompanionLauncherPayload,
  ): OpenCompanionLauncherIntent {
    switch (payload.intent) {
      case OpenCompanionLauncherIntent.Pair:
        return OpenCompanionLauncherIntent.Pair;
      case OpenCompanionLauncherIntent.PilotAuth:
        return OpenCompanionLauncherIntent.PilotAuth;
      case OpenCompanionLauncherIntent.ProtonPassImport:
        return OpenCompanionLauncherIntent.ProtonPassImport;
      case OpenCompanionLauncherIntent.BitwardenImport:
        return OpenCompanionLauncherIntent.BitwardenImport;
    }
  }
}

const normalizedCompanionLauncherIntentSchema = Schema.Literals([
  OpenCompanionLauncherIntent.Pair,
  OpenCompanionLauncherIntent.PilotAuth,
  OpenCompanionLauncherIntent.BitwardenImport,
  OpenCompanionLauncherIntent.ProtonPassImport,
]);
type NormalizedCompanionLauncherPayloadFields = {
  readonly intent: typeof normalizedCompanionLauncherIntentSchema;
};
const normalizedCompanionLauncherPayloadFields: NormalizedCompanionLauncherPayloadFields =
  {
    intent: normalizedCompanionLauncherIntentSchema,
  };

const normalizedCompanionLauncherTypeSchema = Schema.Literal(
  OpenCompanionLauncherMessageType.NookOpenCompanionLauncher,
);
const normalizedCompanionLauncherPayloadSchema = Schema.Struct(
  normalizedCompanionLauncherPayloadFields,
);
const normalizedCompanionLauncherOptionalPayloadSchema = Schema.optional(
  normalizedCompanionLauncherPayloadSchema,
);
type NormalizedCompanionLauncherMessageFields = {
  readonly type: typeof normalizedCompanionLauncherTypeSchema;
  readonly payload: typeof normalizedCompanionLauncherOptionalPayloadSchema;
};
const normalizedCompanionLauncherMessageFields: NormalizedCompanionLauncherMessageFields =
  {
    type: normalizedCompanionLauncherTypeSchema,
    payload: normalizedCompanionLauncherOptionalPayloadSchema,
  };

const NormalizedOpenCompanionLauncherMessageSchema = Schema.Struct(
  normalizedCompanionLauncherMessageFields,
);

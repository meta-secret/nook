import type { ProviderKind } from "$lib/auth/providers";
import type { BackupRestore } from "$lib/vault/first-run";

export enum LoginAccessKind {
  Closed = "closed",
  Ceremony = "ceremony",
  AddProvider = "add-provider",
  Recovery = "recovery",
  Setup = "setup",
}

export enum LoginSetupPurpose {
  Connect = "connect",
  DriveRecovery = "drive-recovery",
}

export type LoginAccessSheet =
  | { readonly kind: LoginAccessKind.Ceremony }
  | { readonly kind: LoginAccessKind.AddProvider }
  | { readonly kind: LoginAccessKind.Recovery }
  | {
      readonly kind: LoginAccessKind.Setup;
      readonly provider: ProviderKind["type"];
      readonly name: string;
      readonly purpose: LoginSetupPurpose;
    };

export type LoginAccess =
  { readonly kind: LoginAccessKind.Closed } | LoginAccessSheet;

export enum GuidedBackupStep {
  Inactive = "inactive",
  ChooseProvider = "choose-provider",
  Restore = "restore",
}

export type GuidedBackup =
  | { readonly kind: GuidedBackupStep.Inactive }
  | { readonly kind: GuidedBackupStep.ChooseProvider }
  | {
      readonly kind: GuidedBackupStep.Restore;
      readonly restore: BackupRestore;
    };

import {
  provider_kind_replication_capability,
  ReplicationSupport,
  type ReplicationType,
} from "$app-wasm";
import type { ProviderKind, StorageProvider } from "$lib/auth/providers";
import { ProviderSetupKinds } from "$lib/vault/provider-setup-kinds";
import { I18N_KEYS } from "../../../../generated/i18n-keys";

/** The cloud service names and marks in the setup picker. */
export enum SetupCloudBrand {
  Drive = "google-drive",
  ICloud = "icloud",
  GitHub = "github",
  S3 = "s3",
}

export type SetupCloudOption = {
  readonly brand: SetupCloudBrand;
  readonly kind: ProviderKind;
  readonly label: string;
  readonly testId: string;
};

export const SETUP_CLOUD_SERVICES: readonly SetupCloudOption[] = [
  {
    brand: SetupCloudBrand.Drive,
    kind: ProviderSetupKinds.GOOGLE_DRIVE,
    label: I18N_KEYS.ProviderPickerGoogleDrive,
    testId: "provider-option-oauth-file",
  },
  {
    brand: SetupCloudBrand.ICloud,
    kind: ProviderSetupKinds.ICLOUD,
    label: I18N_KEYS.ProviderPickerIcloud,
    testId: "provider-option-icloud",
  },
  {
    brand: SetupCloudBrand.GitHub,
    kind: ProviderSetupKinds.GITHUB,
    label: I18N_KEYS.ProviderPickerGithub,
    testId: "provider-option-github",
  },
  {
    brand: SetupCloudBrand.S3,
    kind: ProviderSetupKinds.S3,
    label: I18N_KEYS.ProviderPickerS3,
    testId: "provider-option-s3",
  },
];

export class SetupCloudService {
  constructor(private readonly kind: ProviderKind) {}

  static syncedBrand(mount: StorageProvider): SetupCloudBrand | false {
    if (mount.syncCheckpoint?.state !== "synced") return false;
    const service = SETUP_CLOUD_SERVICES.find((option) =>
      new SetupCloudService(option.kind).matches(mount),
    );
    return service ? service.brand : false;
  }

  matches(provider: StorageProvider): boolean {
    const kind = this.kind;
    const stored = provider.provider;
    return kind.type === "oauth-file"
      ? stored.type === "oauth-file" && stored.preset === kind.preset
      : stored.type === kind.type;
  }

  supports(replication: ReplicationType): boolean {
    const capability = provider_kind_replication_capability(this.kind);
    try {
      return capability.supports(replication) === ReplicationSupport.Supported;
    } finally {
      capability.free();
    }
  }
}

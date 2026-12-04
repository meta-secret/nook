import { I18N_KEYS, type I18nKey } from "../../../generated/i18n-keys";

type HelpExportFormat = {
  readonly sources: readonly I18nKey[];
  readonly format: I18nKey;
};

export const HELP_EXPORT_FORMATS: readonly HelpExportFormat[] = [
  {
    sources: [I18N_KEYS.OnepasswordImportSource],
    format: I18N_KEYS.HelpVisualOnePassword,
  },
  {
    sources: [I18N_KEYS.ApplePasswordsImportSource],
    format: I18N_KEYS.HelpVisualApple,
  },
  {
    sources: [I18N_KEYS.BitwardenImportSource],
    format: I18N_KEYS.HelpVisualBitwarden,
  },
  {
    sources: [I18N_KEYS.HelpVisualChromium, I18N_KEYS.LastpassImportSource],
    format: I18N_KEYS.HelpVisualCsv,
  },
  {
    sources: [I18N_KEYS.DashlaneImportSource],
    format: I18N_KEYS.HelpVisualDashlane,
  },
  {
    sources: [I18N_KEYS.GoogleAuthenticatorImportSource],
    format: I18N_KEYS.HelpVisualQrSet,
  },
  {
    sources: [I18N_KEYS.KeepassxcImportSource, I18N_KEYS.KeeperImportSource],
    format: I18N_KEYS.HelpVisualDatabase,
  },
  {
    sources: [I18N_KEYS.ProtonPassImportSource],
    format: I18N_KEYS.HelpVisualProton,
  },
];

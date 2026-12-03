import { NookVaultManager } from "$app-wasm";
import {
  I18N_KEYS,
  PASSWORD_IMPORT_MESSAGE_KEYS,
} from "../../../generated/i18n-keys";
import { PasswordImportFormat } from "./password-manager-import-state";

async function checkDatabaseSize(file: File): Promise<void> {
  const header = file.slice(
    0,
    NookVaultManager.password_manager_prefix_length(),
  );
  const prefix = new Uint8Array(await header.arrayBuffer());
  try {
    NookVaultManager.check_password_manager_size(prefix, file.size);
  } finally {
    prefix.fill(0);
  }
}

function checkProtonSize(file: File): void {
  NookVaultManager.check_proton_pass_size(file.size);
}

export const PASSWORD_IMPORT_PRESETS = {
  ApplePasswords: {
    providerId: "apple-passwords",
    fileTestId: "apple-passwords-csv-file",
    accept: ".csv,.zip,text/csv,application/zip,application/x-zip-compressed",
    messages: PASSWORD_IMPORT_MESSAGE_KEYS.ApplePasswords,
    format: PasswordImportFormat.Binary,
  },
  ChromePasswords: {
    providerId: "chrome-passwords",
    fileTestId: "chrome-passwords-csv-file",
    accept: ".csv,text/csv",
    messages: PASSWORD_IMPORT_MESSAGE_KEYS.ChromePasswords,
    format: PasswordImportFormat.Text,
  },
  Dashlane: {
    providerId: "dashlane",
    fileTestId: "dashlane-export-file",
    accept: ".csv,.zip,text/csv,application/zip,application/x-zip-compressed",
    messages: PASSWORD_IMPORT_MESSAGE_KEYS.Dashlane,
    format: PasswordImportFormat.Binary,
  },
  KeePassXc: {
    providerId: "keepassxc",
    fileTestId: "keepassxc-csv-file",
    accept: ".kdbx,.csv,application/x-keepass2,text/csv,application/csv",
    messages: PASSWORD_IMPORT_MESSAGE_KEYS.KeePassXc,
    format: PasswordImportFormat.PasswordCapable,
    passwordHint: I18N_KEYS.PasswordImportKdbxHint,
    checkSize: checkDatabaseSize,
  },
  LastPass: {
    providerId: "lastpass",
    fileTestId: "lastpass-csv-file",
    accept: ".csv,text/csv,application/csv",
    messages: PASSWORD_IMPORT_MESSAGE_KEYS.LastPass,
    format: PasswordImportFormat.Text,
  },
  Keeper: {
    providerId: "keeper",
    fileTestId: "keeper-csv-file",
    accept: ".kdbx,.csv,application/x-keepass2,text/csv,application/csv",
    messages: PASSWORD_IMPORT_MESSAGE_KEYS.Keeper,
    format: PasswordImportFormat.PasswordCapable,
    passwordHint: I18N_KEYS.PasswordImportKdbxHint,
    checkSize: checkDatabaseSize,
  },
  OnePassword: {
    providerId: "onepassword",
    fileTestId: "onepassword-pux-file",
    accept: ".1pux,application/zip,application/x-zip-compressed",
    messages: PASSWORD_IMPORT_MESSAGE_KEYS.OnePassword,
    format: PasswordImportFormat.Binary,
  },
  ProtonPass: {
    providerId: "proton-pass",
    fileTestId: "proton-pass-export-file",
    accept:
      ".zip,.pgp,.json,application/pgp-encrypted,application/zip,application/x-zip-compressed,application/json",
    messages: PASSWORD_IMPORT_MESSAGE_KEYS.ProtonPass,
    format: PasswordImportFormat.PasswordCapable,
    passwordHint: I18N_KEYS.PasswordImportProtonHint,
    checkSize: checkProtonSize,
  },
} as const;

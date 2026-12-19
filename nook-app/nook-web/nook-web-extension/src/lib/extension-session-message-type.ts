import type { ExtensionSessionRequest } from '../../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js'

export const ExtensionSessionMessageType = {
  ClassifyGrantAuthority: 'nook:extension-session-classify-grant-authority',
  Reset: 'nook:extension-session-reset',
  Status: 'nook:extension-session-status',
  BeginDevicePassphraseSetup:
    'nook:extension-session-begin-device-passphrase-setup',
  CancelDevicePassphraseSetup:
    'nook:extension-session-cancel-device-passphrase-setup',
  FinishDevicePassphraseSetup:
    'nook:extension-session-finish-device-passphrase-setup',
  UnlockDevicePassphrase: 'nook:extension-session-unlock-device-passphrase',
  BeginPasskeySetup: 'nook:extension-session-begin-passkey-setup',
  FinishPasskeySetup: 'nook:extension-session-finish-passkey-setup',
  RecoverPasskey: 'nook:extension-session-recover-passkey',
  UnlockOptions: 'nook:extension-session-unlock-options',
  UnlockPasskey: 'nook:extension-session-unlock-passkey',
  ImportVault: 'nook:extension-session-import-vault',
  JoinKeyring: 'nook:extension-session-join-keyring',
  ConnectKeyringVault: 'nook:extension-session-connect-keyring-vault',
  RefreshKeyringVaults: 'nook:extension-session-refresh-keyring-vaults',
  BeginKeyringConnection: 'nook:extension-session-begin-keyring-connection',
  CancelKeyringConnection: 'nook:extension-session-cancel-keyring-connection',
  ActivateKeyring: 'nook:extension-session-activate-keyring',
  UpdateVault: 'nook:extension-session-update-vault',
  ExportVaultEventLog: 'ExportVaultEventLog',
  VaultSummary: 'nook:extension-session-vault-summary',
  ListPasskeys: 'nook:extension-session-list-passkeys',
  ListLogins: 'nook:extension-session-list-logins',
  ListSiteSecrets: 'nook:extension-session-list-site-secrets',
  RevealLogin: 'nook:extension-session-reveal-login',
  RevealFocusedLogin: 'nook:extension-session-reveal-focused-login',
  ListPersonalRecords: 'nook:extension-session-list-personal-records',
  RevealPersonalFill: 'nook:extension-session-reveal-personal-fill',
  ListAuthenticators: 'nook:extension-session-list-authenticators',
  AuthenticatorCode: 'nook:extension-session-authenticator-code',
  AuthenticatorEnrollPreview:
    'nook:extension-session-authenticator-enroll-preview',
  AuthenticatorEnrollCode: 'nook:extension-session-authenticator-enroll-code',
  AuthenticatorEnrollConfirm:
    'nook:extension-session-authenticator-enroll-confirm',
  AuthenticatorBackupAttach:
    'nook:extension-session-authenticator-backup-attach',
  PlanLoginSave: 'nook:extension-session-plan-login-save',
  PendingLoginSave: 'nook:extension-session-pending-login-save',
  CommitLoginSave: 'nook:extension-session-commit-login-save',
  DismissLoginSave: 'nook:extension-session-dismiss-login-save',
  CancelPasskey: 'nook:extension-session-cancel-passkey',
  RegisterPasskey: 'nook:extension-session-register-passkey',
  AssertPasskey: 'nook:extension-session-assert-passkey',
  Lock: 'nook:extension-session-lock',
} as const

export type ExtensionSessionMessageType =
  (typeof ExtensionSessionMessageType)[keyof typeof ExtensionSessionMessageType]

type MissingGeneratedSessionMessageType = Exclude<
  ExtensionSessionRequest['type'],
  `${ExtensionSessionMessageType}`
>
type ExtraSessionMessageType = Exclude<
  `${ExtensionSessionMessageType}`,
  ExtensionSessionRequest['type']
>
/** @public Compile-time contract: a drift between this map and the Rust-generated
 * request union fails the typecheck; nothing reads the value. */
export const EXTENSION_SESSION_MESSAGE_TYPE_CONTRACT: [
  MissingGeneratedSessionMessageType,
  ExtraSessionMessageType,
] extends [never, never]
  ? true
  : never = true

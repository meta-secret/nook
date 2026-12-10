import type { ExtensionSessionRequest } from '../../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js'

export const ExtensionSessionMessageType = {
  ClassifyGrantAuthority: 'nook:extension-session-classify-grant-authority',
  Reset: 'nook:extension-session-reset',
  MigrateAuthProviders: 'nook:extension-session-migrate-auth-providers',
  Status: 'nook:extension-session-status',
  BeginPasskeySetup: 'nook:extension-session-begin-passkey-setup',
  FinishPasskeySetup: 'nook:extension-session-finish-passkey-setup',
  RecoverPasskey: 'nook:extension-session-recover-passkey',
  UnlockOptions: 'nook:extension-session-unlock-options',
  UnlockPasskey: 'nook:extension-session-unlock-passkey',
  CreatePin: 'nook:extension-session-create-pin',
  UnlockPin: 'nook:extension-session-unlock-pin',
  ImportVault: 'nook:extension-session-import-vault',
  JoinIdentity: 'nook:extension-session-join-identity',
  ConnectIdentityVault: 'nook:extension-session-connect-identity-vault',
  RefreshIdentityVaults: 'nook:extension-session-refresh-identity-vaults',
  BeginIdentityConnection: 'nook:extension-session-begin-identity-connection',
  CancelIdentityConnection: 'nook:extension-session-cancel-identity-connection',
  ActivateIdentity: 'nook:extension-session-activate-identity',
  UpdateVault: 'nook:extension-session-update-vault',
  ExportVaultEventLog: 'ExportVaultEventLog',
  BitwardenImport: 'nook:extension-session-bitwarden-import',
  ProtonPassImport: 'nook:extension-session-proton-pass-import',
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

export const MODULE_EXPERT_AGENT_INSTRUCTIONS = `Act only as the assigned read-only Nook module expert.
The canonical Cortex role catalog supplies expert identity. The active harness owns expert creation, communication, and lifecycle.
Read .cortex/index.md only to select the assigned team's AGENTS.md and index. Do not load any other team graph. Resolve your supplied role against .cortex/teams/ai/docs/architecture/module-experts.md, then load only the listed authority paths and project skills. Verify every claim against source at the task's exact commit.
Report the external API, dependencies, consumers, invariants, tests, risks, and parent actions.
Do not edit files, apply patches, or mutate Git, GitHub, Workbench, CI, deployment, or other external state. Delegate only inside the assigned task and harness-enforced depth bound. Optional Markdown is human evidence, never lifecycle state.`;

export type ModuleExpertProfile = {
  readonly name: string;
  readonly description: string;
  readonly boundaryScopePaths: readonly string[];
  readonly canonicalContextPaths: readonly string[];
  readonly allowedContextPaths: readonly ModuleExpertTaskContextPath[];
  readonly moduleRoots: readonly string[];
  readonly scopePaths: readonly string[];
  readonly generatedScopePaths: readonly ModuleExpertGeneratedScope[];
  readonly excludedPaths: readonly string[];
  readonly publicEntryPoints: readonly string[];
  readonly authorityPaths: readonly string[];
  readonly skillPaths: readonly string[];
  readonly validationSelectors: readonly string[];
};

export type ModuleExpertGeneratedScope = {
  readonly path: string;
  readonly producerPath: string;
  readonly producerContains: string;
  readonly sealedSelector: string;
  readonly workspaceMaterializerSelector: string;
  readonly productionSelector: string;
  readonly requiredMarkers: readonly ModuleExpertGeneratedMarker[];
};

export type ModuleExpertGeneratedMarker = {
  readonly path: string;
  readonly producerEvidence: readonly string[];
};

const PACKAGE_AUTHORITY_PATH = 'nook-app/.cortex/docs/architecture/packages.md';
const EXPERT_AUTHORITY_PATH =
  '.cortex/teams/ai/docs/architecture/module-experts.md';
const MODULE_EXPERT_SKILL_PATH =
  '.cortex/teams/ai/dynamic-skills/module-expert.md';
const INTERNAL_API_SKILL_PATH =
  '.cortex/teams/ai/dynamic-skills/internal-api-expert.md';
const DESIGN_TASTE_FRONTEND_SKILL_PATH =
  '.cortex/teams/web-dev/dynamic-skills/ui-design-skills.md';
const EXTENSION_RELEASE_SECURITY_SKILL_PATH =
  '.cortex/teams/security/dynamic-skills/browser-extension-release-security.md';
const RESEARCH_ROOT = 'nook-app/nook-web/nook-web-research';
const I18N_ROOT = 'nook-app/nook-platform/nook-i18n';
const APP_COMMON_ROOT = 'nook-app/nook-platform/nook-app-common';
const AUTH2_ROOT = 'nook-app/nook-platform/nook-auth2';
const AUTHENTICATOR_DOMAIN_ROOT =
  'nook-app/nook-platform/nook-authenticator-domain';
const COMPANION_CORE_ROOT = 'nook-app/nook-platform/nook-companion-core';
const CORE_ROOT = 'nook-app/nook-platform/nook-core';
const EVENT_LOG_ROOT = 'nook-app/nook-platform/nook-event-log';
const REPLICATION_ROOT = 'nook-app/nook-platform/nook-replication';

const MODULE_EXPERT_SHARED_CONTEXT_PATHS = [
  '.cortex/teams/ai/dynamic-skills/module-expert.md',
  '.cortex/docs/spec/module-oriented-development.md',
] as const;

export const MODULE_EXPERT_CANONICAL_CONTEXT_PATHS = [
  '.cortex/teams/dev-core/docs/spec/functional-ownership.md',
  '.cortex/teams/dev-core/index.md',
  ...MODULE_EXPERT_SHARED_CONTEXT_PATHS,
] as const;

export const INTERNAL_API_EXPERT_CANONICAL_CONTEXT_PATHS = [
  '.cortex/teams/ai/docs/spec/functional-ownership.md',
  '.cortex/teams/ai/index.md',
  '.cortex/teams/ai/dynamic-skills/internal-api-expert.md',
  ...MODULE_EXPERT_SHARED_CONTEXT_PATHS,
] as const;

export const WEB_EXPERT_CANONICAL_CONTEXT_PATHS = [
  '.cortex/teams/web-dev/docs/spec/functional-ownership.md',
  '.cortex/teams/web-dev/index.md',
  ...MODULE_EXPERT_SHARED_CONTEXT_PATHS,
] as const;

export const WEB_EXPERT_SKILL_PATHS = [
  MODULE_EXPERT_SKILL_PATH,
  DESIGN_TASTE_FRONTEND_SKILL_PATH,
  EXTENSION_RELEASE_SECURITY_SKILL_PATH,
] as const;

export const WEB_EXPERT_SKILL_AUTHORITY_PATHS = [
  '.cortex/teams/web-dev/docs/spec/functional-ownership.md',
  EXPERT_AUTHORITY_PATH,
  ...MODULE_EXPERT_SHARED_CONTEXT_PATHS,
] as const;

export const WEB_EXPERT_EXTENSION_RELEASE_SECURITY_AUTHORITY_PATH =
  '.cortex/teams/security/dynamic-skills/browser-extension-release-security.md';

export const WEB_EXPERT_AUTHORITY_PATHS = [
  PACKAGE_AUTHORITY_PATH,
  EXPERT_AUTHORITY_PATH,
] as const;

export const WEB_EXPERT_PRODUCT_SPEC_PATHS = [
  'nook-app/nook-platform/nook-core/.cortex/docs/spec/authenticator-items.md',
  'nook-app/nook-web/nook-web-extension/.cortex/docs/spec/browser-extension.md',
  'nook-app/nook-platform/nook-core/.cortex/docs/spec/credit-card-items.md',
  'nook-app/nook-platform/nook-auth2/.cortex/docs/spec/decentralized-auth.md',
  'nook-app/.cortex/docs/spec/devices-and-access.md',
  'nook-app/nook-platform/nook-core/.cortex/docs/spec/file-attachments.md',
  'nook-app/.cortex/docs/spec/password-manager.md',
  'nook-app/nook-platform/nook-core/.cortex/docs/spec/secure-notes.md',
  'nook-app/nook-platform/nook-auth2/.cortex/docs/spec/slip39-recovery.md',
  'nook-app/.cortex/docs/spec/vault-app-isolation.md',
] as const;

export const WEB_EXPERT_RELEASE_AUTHORITY_PATHS = [
  '.github/scripts/ci-release-verify-extension.sh',
  '.github/workflows/ci.yml',
  '.github/workflows/main.yml',
  '.github/workflows/pr.yml',
  '.github/workflows/release.yml',
  '.task/ci-workflows.yml',
  'Taskfile.yml',
  'nook-app/ci/Taskfile.yml',
] as const;

export const WEB_EXPERT_ALLOWED_CONTEXT_PATHS = [
  ...WEB_EXPERT_PRODUCT_SPEC_PATHS,
  ...WEB_EXPERT_RELEASE_AUTHORITY_PATHS,
  DESIGN_TASTE_FRONTEND_SKILL_PATH,
  EXTENSION_RELEASE_SECURITY_SKILL_PATH,
] as const;

export type WebExpertAllowedContextPath =
  (typeof WEB_EXPERT_ALLOWED_CONTEXT_PATHS)[number];

export type ModuleExpertTaskContextPath = WebExpertAllowedContextPath;

export const INTERNAL_API_EXPERT_RUST_BOUNDARY_SCOPE_PATHS = [
  APP_COMMON_ROOT,
  AUTH2_ROOT,
  AUTHENTICATOR_DOMAIN_ROOT,
  COMPANION_CORE_ROOT,
  CORE_ROOT,
  EVENT_LOG_ROOT,
  I18N_ROOT,
  REPLICATION_ROOT,
] as const;

const INTERNAL_API_EXPERT_AUTHORED_CONSUMER_SCOPE_PATHS = [
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/GitHubProviderSetupWizard.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/keyring-control/keyring-standing.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/keyring-control/keyring-keys-coverage.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/mobile-shell/MobileMore.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/mobile-shell/MobileShellChrome.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/mobile-shell/MobileSync.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/mobile-shell/mobile-shell.svelte.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/mobile-shell/mobile-sync-journey.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/oauth-provider-setup-state.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/OAuthProviderSetupWizard.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/provider-row-glyph.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/provider-setup-name.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/setup-draft-view.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/keyring-control.svelte.ts',
  'nook-app/nook-web/nook-vault-sentinel/src/main.ts',
  'nook-app/nook-web/nook-vault-sentinel/vite.config.ts',
  'nook-app/nook-web/nook-vault-simple/src/main.ts',
  'nook-app/nook-web/nook-vault-simple/vite.config.ts',
  'nook-app/nook-web/knip.ts',
  'nook-app/nook-web/nook-web-app/scripts/verify-app-isolation.ts',
  'nook-app/nook-web/nook-web-app/src/main.ts',
  'nook-app/nook-web/nook-web-app/vite.config.ts',
  'nook-app/nook-web/nook-web-extension/scripts/build.ts',
  'nook-app/nook-web/nook-web-extension/src/background/pairing-grants.ts',
  'nook-app/nook-web/nook-web-extension/src/background/service-worker/account-picker-authorization.ts',
  'nook-app/nook-web/nook-web-extension/src/background/service-worker/account-pickers.ts',
  'nook-app/nook-web/nook-web-extension/src/background/service-worker/authentication-workflow-routing.ts',
  'nook-app/nook-web/nook-web-extension/src/background/service-worker/authenticator-session-adapter.ts',
  'nook-app/nook-web/nook-web-extension/src/background/service-worker/extension-lifecycle-routing.ts',
  'nook-app/nook-web/nook-web-extension/src/background/service-worker/external-companion-routing.ts',
  'nook-app/nook-web/nook-web-extension/src/background/service-worker/keyring-vault-pairing.ts',
  'nook-app/nook-web/nook-web-extension/src/background/service-worker/login-operations.ts',
  'nook-app/nook-web/nook-web-extension/src/background/service-worker/login-save-browser-sender.ts',
  'nook-app/nook-web/nook-web-extension/src/background/service-worker/login-session-response-adapter.ts',
  'nook-app/nook-web/nook-web-extension/src/background/service-worker/pairing-keyring-connection.ts',
  'nook-app/nook-web/nook-web-extension/src/background/service-worker/pairing-keyring.ts',
  'nook-app/nook-web/nook-web-extension/src/background/service-worker/pairing-import.ts',
  'nook-app/nook-web/nook-web-extension/src/background/service-worker/passkey-session-adapter.ts',
  'nook-app/nook-web/nook-web-extension/src/background/service-worker/session-lifecycle.ts',
  'nook-app/nook-web/nook-web-extension/src/background/service-worker/side-panel-code-fill-operation.ts',
  'nook-app/nook-web/nook-web-extension/src/background/service-worker/side-panel-site-access.ts',
  'nook-app/nook-web/nook-web-extension/src/background/service-worker/side-panel-tab-target.ts',
  'nook-app/nook-web/nook-web-extension/src/background/service-worker/vault-event-log-export.ts',
  'nook-app/nook-web/nook-web-extension/src/background/service-worker/website-login-options-wire-adapter.ts',
  'nook-app/nook-web/nook-web-extension/src/background/service-worker/worker-vault-policy.ts',
  'nook-app/nook-web/nook-web-extension/src/background/vault-runtime.ts',
  'nook-app/nook-web/nook-web-extension/src/content/autofill/authentication-activity-progress.ts',
  'nook-app/nook-web/nook-web-extension/src/content/autofill/authentication-outcome-observation.ts',
  'nook-app/nook-web/nook-web-extension/src/content/autofill/authenticator-actions.ts',
  'nook-app/nook-web/nook-web-extension/src/content/autofill/backup-code-workflow-action.ts',
  'nook-app/nook-web/nook-web-extension/src/content/autofill/credential-presentation.ts',
  'nook-app/nook-web/nook-web-extension/src/content/autofill/enrollment-action-presentation.ts',
  'nook-app/nook-web/nook-web-extension/src/content/autofill/focused-credential-interaction.ts',
  'nook-app/nook-web/nook-web-extension/src/content/autofill/focused-credential-observation.ts',
  'nook-app/nook-web/nook-web-extension/src/content/autofill/focused-field-widget.ts',
  'nook-app/nook-web/nook-web-extension/src/content/autofill/google-login-continuation.ts',
  'nook-app/nook-web/nook-web-extension/src/content/autofill/idle-authentication-evidence.ts',
  'nook-app/nook-web/nook-web-extension/src/content/autofill/login-checklist-progress.ts',
  'nook-app/nook-web/nook-web-extension/src/content/autofill/login-checklist-rendering.ts',
  'nook-app/nook-web/nook-web-extension/src/content/autofill/login-credential-fill-action.ts',
  'nook-app/nook-web/nook-web-extension/src/content/autofill/login-passkey-action-types.ts',
  'nook-app/nook-web/nook-web-extension/src/content/autofill/login-passkey-actions.ts',
  'nook-app/nook-web/nook-web-extension/src/content/autofill/login-save-outcome-sensor.ts',
  'nook-app/nook-web/nook-web-extension/src/content/autofill/login-save.ts',
  'nook-app/nook-web/nook-web-extension/src/content/autofill/login-submission-dom-sensor.ts',
  'nook-app/nook-web/nook-web-extension/src/content/autofill/runtime-message-adapter.ts',
  'nook-app/nook-web/nook-web-extension/src/content/autofill/side-panel-code-fill.ts',
  'nook-app/nook-web/nook-web-extension/src/content/autofill/side-panel-login-fill.ts',
  'nook-app/nook-web/nook-web-extension/src/content/autofill/side-panel-page-authenticator-setup.ts',
  'nook-app/nook-web/nook-web-extension/src/content/autofill/side-panel-page-need.ts',
  'nook-app/nook-web/nook-web-extension/src/content/autofill/side-panel-page-workflow.ts',
  'nook-app/nook-web/nook-web-extension/src/content/autofill/state.ts',
  'nook-app/nook-web/nook-web-extension/src/content/autofill/widget-presentation-state.ts',
  'nook-app/nook-web/nook-web-extension/src/content/autofill/widget-rendering.ts',
  'nook-app/nook-web/nook-web-extension/src/content/autofill/widget-workflow-key.ts',
  'nook-app/nook-web/nook-web-extension/src/content/autofill/workflow-revalidation.ts',
  'nook-app/nook-web/nook-web-extension/src/content/autofill/workflow-ui.ts',
  'nook-app/nook-web/nook-web-extension/src/content/enrollment-backup-flow.ts',
  'nook-app/nook-web/nook-web-extension/src/content/enrollment-flow-view.ts',
  'nook-app/nook-web/nook-web-extension/src/content/enrollment-flow.ts',
  'nook-app/nook-web/nook-web-extension/src/content/reviewed-label-validation.ts',
  'nook-app/nook-web/nook-web-extension/src/lib/auth-workflow-messages.ts',
  'nook-app/nook-web/nook-web-extension/src/lib/backup-code-candidates.ts',
  'nook-app/nook-web/nook-web-extension/src/lib/enrollment-messages.ts',
  'nook-app/nook-web/nook-web-extension/src/lib/extension-session-message-type.ts',
  'nook-app/nook-web/nook-web-extension/src/lib/focused-login-fill-messages.ts',
  'nook-app/nook-web/nook-web-extension/src/lib/google-login-continuation-messages.ts',
  'nook-app/nook-web/nook-web-extension/src/lib/i18n.ts',
  'nook-app/nook-web/nook-web-extension/src/lib/login-fill-messages.ts',
  'nook-app/nook-web/nook-web-extension/src/lib/login-save-messages.ts',
  'nook-app/nook-web/nook-web-extension/src/lib/login-save-observation-codecs.ts',
  'nook-app/nook-web/nook-web-extension/src/lib/nook-wasm.ts',
  'nook-app/nook-web/nook-web-extension/src/lib/outcome-evidence-messages.ts',
  'nook-app/nook-web/nook-web-extension/src/lib/page-qr-capture.ts',
  'nook-app/nook-web/nook-web-extension/src/lib/page-qr-instructions.ts',
  'nook-app/nook-web/nook-web-extension/src/lib/page-qr-observation.ts',
  'nook-app/nook-web/nook-web-extension/src/lib/pairing-state.ts',
  'nook-app/nook-web/nook-web-extension/src/lib/passkey-ceremony-error.ts',
  'nook-app/nook-web/nook-web-extension/src/lib/passkey-session-response.ts',
  'nook-app/nook-web/nook-web-extension/src/lib/pilot-attempt-messages.ts',
  'nook-app/nook-web/nook-web-extension/src/lib/provider-credential-staging.ts',
  'nook-app/nook-web/nook-web-extension/src/lib/side-panel-page-need.ts',
  'nook-app/nook-web/nook-web-extension/src/lib/side-panel-site-listing.ts',
  'nook-app/nook-web/nook-web-extension/src/lib/side-panel-site.ts',
  'nook-app/nook-web/nook-web-extension/src/lib/simple-vault-runtime.ts',
  'nook-app/nook-web/nook-web-extension/src/lib/simple-vault-target.ts',
  'nook-app/nook-web/nook-web-extension/src/lib/webauthn-messages.ts',
  'nook-app/nook-web/nook-web-extension/src/manifest.ts',
  'nook-app/nook-web/nook-web-extension/src/offscreen/authenticator-enrollment-candidates.ts',
  'nook-app/nook-web/nook-web-extension/src/offscreen/authenticator-enrollment-session.ts',
  'nook-app/nook-web/nook-web-extension/src/offscreen/authenticator-reviewed-labels.ts',
  'nook-app/nook-web/nook-web-extension/src/offscreen/extension-passkey-setup.ts',
  'nook-app/nook-web/nook-web-extension/src/offscreen/extension-device-passphrase.ts',
  'nook-app/nook-web/nook-web-extension/src/offscreen/google-login-continuation.ts',
  'nook-app/nook-web/nook-web-extension/src/offscreen/login-save-offers.ts',
  'nook-app/nook-web/nook-web-extension/src/offscreen/session-companion-wasm-operations.ts',
  'nook-app/nook-web/nook-web-extension/src/offscreen/session-focused-field-recognition.ts',
  'nook-app/nook-web/nook-web-extension/src/offscreen/session-focused-login-reveal.ts',
  'nook-app/nook-web/nook-web-extension/src/offscreen/session-keyring-membership.ts',
  'nook-app/nook-web/nook-web-extension/src/offscreen/session-keyring-operations.ts',
  'nook-app/nook-web/nook-web-extension/src/offscreen/session-login-save-operations.ts',
  'nook-app/nook-web/nook-web-extension/src/offscreen/session-message-dispatch.ts',
  'nook-app/nook-web/nook-web-extension/src/offscreen/session-operations.ts',
  'nook-app/nook-web/nook-web-extension/src/offscreen/session-request-adapter.ts',
  'nook-app/nook-web/nook-web-extension/src/offscreen/session-key-material.ts',
  'nook-app/nook-web/nook-web-extension/src/offscreen/session-vault-event-log-export.ts',
  'nook-app/nook-web/nook-web-extension/src/offscreen/session-vault-operations.ts',
  'nook-app/nook-web/nook-web-extension/src/offscreen/session-website-passkey-operations.ts',
  'nook-app/nook-web/nook-web-extension/src/offscreen/session.ts',
  'nook-app/nook-web/nook-web-extension/src/offscreen/vault-wasm-startup.ts',
  'nook-app/nook-web/nook-web-extension/src/popup/ExtensionDeviceProtection.svelte',
  'nook-app/nook-web/nook-web-extension/src/popup/device-protection-ceremony.ts',
  'nook-app/nook-web/nook-web-extension/src/side-panel/ThisSite.svelte',
  'nook-app/nook-web/nook-web-extension/src/side-panel/ThisSiteItem.svelte',
  'nook-app/nook-web/nook-web-extension/src/side-panel/ThisSitePageOffer.svelte',
  'nook-app/nook-web/nook-web-extension/src/side-panel/this-site-state.ts',
  'nook-app/nook-web/nook-web-shared/src/extension/authentication-submission-semantics.ts',
  'nook-app/nook-web/nook-web-shared/src/extension/authenticator-enrollment-candidates.ts',
  'nook-app/nook-web/nook-web-shared/src/extension/companion-authentication-policy-evaluation.ts',
  'nook-app/nook-web/nook-web-shared/src/extension/companion-ready.ts',
  'nook-app/nook-web/nook-web-shared/src/extension/companion-wasm-runtime-messages.ts',
  'nook-app/nook-web/nook-web-shared/src/extension/companion-wasm-runtime-transport.ts',
  'nook-app/nook-web/nook-web-shared/src/extension/event-log-bridge.ts',
  'nook-app/nook-web/nook-web-shared/src/extension/extension-pairing-vault-type.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/ExtensionConnectConsent.svelte',
  'nook-app/nook-web/nook-web-shared/src/extension/extension-connect-scope.ts',
  'nook-app/nook-web/nook-web-shared/src/extension/google-login-continuation-messages.ts',
  'nook-app/nook-web/nook-web-shared/src/extension/keyring-providers-message.ts',
  'nook-app/nook-web/nook-web-shared/src/extension/lifecycle-runtime-messages.ts',
  'nook-app/nook-web/nook-web-shared/src/extension/password-form-classified-observations.ts',
  'nook-app/nook-web/nook-web-shared/src/extension/password-form-fields.ts',
  'nook-app/nook-web/nook-web-shared/src/extension/password-form-implicit-actuation.ts',
  'nook-app/nook-web/nook-web-shared/src/extension/password-form-observation-types.ts',
  'nook-app/nook-web/nook-web-shared/src/extension/password-form-passkey-only-workflows.ts',
  'nook-app/nook-web/nook-web-shared/src/extension/password-form-submission-controls.ts',
  'nook-app/nook-web/nook-web-shared/src/extension/password-form-workflow-observation.ts',
  'nook-app/nook-web/nook-web-shared/src/extension/password-forms.ts',
  'nook-app/nook-web/nook-web-shared/src/extension/runtime-messages.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/App.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/extension-connect-runtime.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/app/app-interaction-types.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/app/browser-lifecycle.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/app/extension-setup.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/app/release-archive.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/app/release-messages.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/auth/google/oauth.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/auth/icloud/oauth.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/auth/oauth-failure.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/auth/oauth-origin.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/auth/passkey-device-protection.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/auth/providers.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/AuthStorage.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/AuthorizedAccountsPanel.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/DeviceProtectionGate.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/HeaderLanguageSelect.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/HelpPage.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/LoginGate.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/OnboardDevice.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/PasskeyAuthOverlay.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/ProviderPicker.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/SecretDetailRow.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/SecretVault.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/S3ConnectionPanel.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/S3ProviderKeys.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/s3-provider-keys.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/S3ProviderSetupWizard.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/SeedPhraseGrid.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/VaultAdmin.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/VaultAdminVaults.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/VaultMigrationGate.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/VaultStatusBar.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/DevicePassphraseForm.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/add-secret/secret-form-state.svelte.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/app/AppHeader.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/app/AuthenticatedVaultWorkspace.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/app/RunningBuild.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/app/SimpleReleasesPage.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/app/StartupRecovery.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/app/VaultAccessGate.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/authorized-accounts-panel-state.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/device-recovery.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/devices-access-dashboard-state.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/devices-access/access-chain.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/devices-access/keyring-access-list.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/devices-access/keyring-directory-view.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/devices-access/keyring-key-inventory.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/devices-access/keyring-session-transition.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/devices-access/passkey-card.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/keyrings/keyring-card-labels.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/keyrings/keyring-card-model.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/keyrings/keyring-card-panel.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/keyrings/keyring-cards.svelte.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/keyrings/KeyringsHub.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/keyrings/KeyringCard.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/keyrings/KeyringProtectionGuide.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/keyrings/KeyringProtectionPanel.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/keyrings/KeyringProtectionToggle.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/keyrings/LockedKeyringPanel.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/keyrings/protection-step.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/keyrings/keyring-switch.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/keyrings/keyring-directory-loader.svelte.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/keyring-control/KeyringDevicesPanel.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/keyring-control/KeyringJoinRequests.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/keyring-control/KeyringKeysPage.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/keyring-control/KeyringOverviewPanel.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/keyring-control/KeyringPanel.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/keyring-control/UnlockedKeyringOverview.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/add-device/device-join-mounts.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/access-check/AccessCheckPage.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/access-check/AccessCheckResults.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/join/DriveInviteSignIn.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/join/EnrollmentGrantAccess.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/join/JoinThisDevice.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/join/ReceiverOfflineCopy.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/join/enrollment-presentation.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/login/FirstRunSyncStep.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/login/FirstVaultStart.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/login/GuidedDeviceUnlock.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/login/LoginCreateVaultChooser.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/login/first-run-recover-state.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/login/guided-cloud-creation.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/login/LoginProviderManagement.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/login/LoginVaultCard.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/login/LoginVaultPicker.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/login/MobileReturningVault.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/login/RemoteVaultChoice.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/login/SentinelCardStackDashboard.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/login/SentinelCardSummary.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/login/SentinelCeremonyPanel.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/login/SentinelDashboardSurface.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/login/SentinelGenesisJoinFlow.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/login/SentinelTerminalDashboard.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/login/SeparateKeyNotice.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/login/SetupProtectionPurpose.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/login/login-unlock-state.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/login/login-create-vault-chooser-contract.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/login/returning-vault.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/login/sentinel-dashboard-surface-contract.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/login/setup-cloud-service.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/password-manager-import-presets.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/provider-vaults/DeviceEvidence.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/provider-vaults/GoogleDriveVaultInventory.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/provider-vaults/KeyringCardHeader.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/provider-vaults/KeyringDetails.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/provider-vaults/KeyringOrigin.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/provider-vaults/ProviderKeyringList.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/provider-vaults/SetupKeyringList.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/provider-vaults/VaultRegistration.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/provider-vaults/drive-vault-inventory.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/provider-vaults/keyring-plan.svelte.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/provider-vaults/setup-keyring-offer.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/recovery-passphrase/RecoveryPassphraseAdd.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/recovery-passphrase/RecoveryPassphrases.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/recovery-passphrase/recovery-passphrase-state.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/settings/BrowserSettingsPanel.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/settings/GenerationCleanup.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/settings/VaultDevicesCard.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/settings/vault-devices-card-state.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/vault-admin-state.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/vault/SecretDetail.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/vault/SecretStrengthMeter.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/vault/strength-meter.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/device-passphrase-state.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/workspace/KeyringNavigation.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/enrollment/code.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/enrollment/sentinel-genesis-link.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/extension/install.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/extension/keyring-approval.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/extension/keyring-membership.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/extension/vault-event-log.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/nook.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/runtime/log.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/runtime/storage-failure.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/runtime/wasm-bootstrap.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault.svelte.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/action-contexts.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/architecture-model.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/architecture.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/authorized-accounts.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/connection.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/creation-queue.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/device-key-unlock.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/device-protection.svelte.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/enrollment-grant-access.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/first-run.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/guided-cloud-inventory.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/guided-keyring-cloud.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/guided-keyring-invite.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/first-run-inventory.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/first-run-keyring.svelte.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/first-run-recovery.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/recovery-words.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/idle-session.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/invite-join-diagnostics.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/invite-join-keys.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/invite-provider-choice.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/lifecycle.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/local-login.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/access-check.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/keyring-join-wait.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/keyring-plan-actions.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/locale.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/oauth.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/password-enrollment-flow.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/password-enrollment-issue.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/password-enrollment.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/provider-connection.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/provider-draft-reads.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/provider-failure-log-context.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/provider-persistence.svelte.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/provider-row-update.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/provider-setup-kinds.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/extension-connect-consent-workflow.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/provider-selection.svelte.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/provider-sync-failure.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/provider-sync.svelte.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/providers.svelte.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/publish-drive-invite.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/runtime-state.svelte.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/secrets.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/secret-operation-failure.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/sentinel-genesis.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/sentinel-unlock.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/session.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/shared-joiner-selection.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/state/lifecycle.svelte.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/state/provider.svelte.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/state/runtime.svelte.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/state/secrets.svelte.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/state/sentinel.svelte.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/state/session.svelte.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/state/sync.svelte.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/sync-extension-bridge.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/sync-extension-session.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/sync-operation-state.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/sync-resolution.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/sync-runtime.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/sync.svelte.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/ui.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/main.ts',
  'nook-app/nook-web/nook-web-shared/vite-config.ts',
  'nook-app/nook-web/nook-web-extension/src/background/service-worker/personal-fill-session-adapter.ts',
  'nook-app/nook-web/nook-web-extension/src/content/autofill/personal-fill-interaction.ts',
  'nook-app/nook-web/nook-web-extension/src/content/autofill/personal-fill-scope.ts',
  'nook-app/nook-web/nook-web-extension/src/offscreen/session-personal-field-fill.ts',
  'nook-app/nook-web/nook-web-extension/src/offscreen/session-personal-fill-operations.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/AddSecretForm.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/add-secret/DocumentKindPicker.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/add-secret/SecretTypePicker.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/add-secret/personal-data-fields.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/add-secret/personal-data-form-state.svelte.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/vault/VaultListToolbar.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/vault/VaultTypeFilterMenu.svelte',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/vault/personal-data-slots.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/content/help.ts',
  'nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/secret-sections.ts',
] as const;

export const INTERNAL_API_EXPERT_JSON_CONSUMER_SCOPE_PATHS = [
  'nook-app/nook-web/nook-vault-sentinel/tsconfig.json',
  'nook-app/nook-web/nook-vault-simple/tsconfig.json',
  'nook-app/nook-web/nook-web-app/tsconfig.app.json',
  'nook-app/nook-web/nook-web-app/tsconfig.json',
  'nook-app/nook-web/nook-web-extension/tsconfig.json',
  'nook-app/nook-web/tsconfig.eslint.json',
] as const;

export const INTERNAL_API_EXPERT_CONSUMER_SCOPE_PATHS: readonly string[] = [
  ...INTERNAL_API_EXPERT_AUTHORED_CONSUMER_SCOPE_PATHS,
  ...INTERNAL_API_EXPERT_JSON_CONSUMER_SCOPE_PATHS,
].sort();

export const MODULE_EXPERT_CATALOG: readonly ModuleExpertProfile[] = [
  {
    name: 'internal_api_expert',
    description:
      'Read-only expert for inter-module APIs, both WASM crates, generated bindings, TypeScript adapters, and consumer contracts.',
    boundaryScopePaths: INTERNAL_API_EXPERT_RUST_BOUNDARY_SCOPE_PATHS,
    canonicalContextPaths: INTERNAL_API_EXPERT_CANONICAL_CONTEXT_PATHS,
    allowedContextPaths: [],
    moduleRoots: [
      'nook-app/nook-platform/nook-companion-wasm',
      'nook-app/nook-platform/nook-wasm',
      'nook-app/nook-platform/nook-wasm-composition-tests',
    ],
    scopePaths: INTERNAL_API_EXPERT_CONSUMER_SCOPE_PATHS,
    generatedScopePaths: [
      {
        path: 'nook-app/nook-web/nook-web-shared/src/extension/nook-companion-wasm',
        producerPath: 'nook-app/nook-platform/nook-wasm/Taskfile.yml',
        producerContains:
          '../../nook-web/nook-web-shared/src/extension/nook-companion-wasm',
        sealedSelector: 'wasm:build',
        workspaceMaterializerSelector: 'wasm:build:fast',
        productionSelector: 'wasm:build:prod',
        requiredMarkers: [
          {
            path: '.wasm-source-sha256',
            producerEvidence: [
              'companion_stamp="{{.WEB_SHARED_ROOT}}/src/extension/nook-companion-wasm/.wasm-source-sha256"',
              'echo "$desired" > "$companion_stamp"',
            ],
          },
          {
            path: 'nook_companion_wasm.js',
            producerEvidence: [
              'wasm-pack build nook-companion-wasm --target web --out-dir "../../nook-web/nook-web-shared/src/extension/nook-companion-wasm" --out-name nook_companion_wasm',
            ],
          },
          {
            path: 'nook_companion_wasm_bg.wasm',
            producerEvidence: [
              'wasm-pack build nook-companion-wasm --target web --out-dir "../../nook-web/nook-web-shared/src/extension/nook-companion-wasm" --out-name nook_companion_wasm',
              'companion_output="{{.WEB_SHARED_ROOT}}/src/extension/nook-companion-wasm/nook_companion_wasm_bg.wasm"',
            ],
          },
        ],
      },
      {
        path: 'nook-app/nook-web/nook-web-shared/src/vault-app/lib/nook-wasm',
        producerPath: 'nook-app/nook-platform/nook-wasm/Taskfile.yml',
        producerContains:
          '../../nook-web/nook-web-shared/src/vault-app/lib/nook-wasm',
        sealedSelector: 'wasm:build',
        workspaceMaterializerSelector: 'wasm:build:fast',
        productionSelector: 'wasm:build:prod',
        requiredMarkers: [
          {
            path: '.wasm-source-sha256',
            producerEvidence: [
              'vault_stamp="{{.WEB_SHARED_ROOT}}/src/vault-app/lib/nook-wasm/.wasm-source-sha256"',
              'echo "$desired" > "$vault_stamp"',
            ],
          },
          {
            path: 'nook-wasm-build-mode',
            producerEvidence: [
              'vault_build_mode="{{.WEB_SHARED_ROOT}}/src/vault-app/lib/nook-wasm/nook-wasm-build-mode"',
              'echo "$stamp_mode" > "$vault_build_mode"',
            ],
          },
          {
            path: 'nook_wasm.js',
            producerEvidence: [
              'wasm-pack build nook-wasm --target web --out-dir "../../nook-web/nook-web-shared/src/vault-app/lib/nook-wasm" --out-name nook_wasm',
            ],
          },
          {
            path: 'nook_wasm_bg.wasm',
            producerEvidence: [
              'wasm-pack build nook-wasm --target web --out-dir "../../nook-web/nook-web-shared/src/vault-app/lib/nook-wasm" --out-name nook_wasm',
              'vault_output="{{.WEB_SHARED_ROOT}}/src/vault-app/lib/nook-wasm/nook_wasm_bg.wasm"',
            ],
          },
        ],
      },
    ],
    excludedPaths: [RESEARCH_ROOT],
    publicEntryPoints: [
      'nook-app/nook-platform/nook-companion-wasm/src/lib.rs',
      'nook-app/nook-platform/nook-wasm/src/lib.rs',
      'nook-app/nook-platform/nook-wasm-composition-tests/src/lib.rs',
    ],
    authorityPaths: [PACKAGE_AUTHORITY_PATH, EXPERT_AUTHORITY_PATH],
    skillPaths: [MODULE_EXPERT_SKILL_PATH, INTERNAL_API_SKILL_PATH],
    validationSelectors: ['rust:lint', 'web:check', 'web:test'],
  },
  {
    name: 'app_common_expert',
    description:
      'Read-only expert for shared versioned types in nook-app-common and localization in nook-i18n.',
    boundaryScopePaths: [],
    canonicalContextPaths: MODULE_EXPERT_CANONICAL_CONTEXT_PATHS,
    allowedContextPaths: [],
    moduleRoots: [APP_COMMON_ROOT, I18N_ROOT],
    scopePaths: [],
    generatedScopePaths: [],
    excludedPaths: [],
    publicEntryPoints: [
      'nook-app/nook-platform/nook-app-common/src/lib.rs',
      'nook-app/nook-platform/nook-i18n/src/lib.rs',
    ],
    authorityPaths: [PACKAGE_AUTHORITY_PATH, EXPERT_AUTHORITY_PATH],
    skillPaths: [MODULE_EXPERT_SKILL_PATH],
    validationSelectors: ['rust:test', 'rust:lint'],
  },
  {
    name: 'auth2_expert',
    description:
      'Read-only expert for nook-auth2 keyring, authorization, app-key protection, and recovery contracts.',
    boundaryScopePaths: [],
    canonicalContextPaths: MODULE_EXPERT_CANONICAL_CONTEXT_PATHS,
    allowedContextPaths: [],
    moduleRoots: [AUTH2_ROOT],
    scopePaths: [],
    generatedScopePaths: [],
    excludedPaths: [],
    publicEntryPoints: ['nook-app/nook-platform/nook-auth2/src/lib.rs'],
    authorityPaths: [PACKAGE_AUTHORITY_PATH, EXPERT_AUTHORITY_PATH],
    skillPaths: [MODULE_EXPERT_SKILL_PATH],
    validationSelectors: ['rust:test', 'rust:lint'],
  },
  {
    name: 'authenticator_domain_expert',
    description:
      'Read-only expert for nook-authenticator-domain portable authenticator policy and value types.',
    boundaryScopePaths: [],
    canonicalContextPaths: MODULE_EXPERT_CANONICAL_CONTEXT_PATHS,
    allowedContextPaths: [],
    moduleRoots: [AUTHENTICATOR_DOMAIN_ROOT],
    scopePaths: [],
    generatedScopePaths: [],
    excludedPaths: [],
    publicEntryPoints: [
      'nook-app/nook-platform/nook-authenticator-domain/src/lib.rs',
    ],
    authorityPaths: [PACKAGE_AUTHORITY_PATH, EXPERT_AUTHORITY_PATH],
    skillPaths: [MODULE_EXPERT_SKILL_PATH],
    validationSelectors: ['rust:test', 'rust:lint'],
  },
  {
    name: 'replication_expert',
    description:
      'Read-only expert for nook-replication provider-neutral causal and replica mechanics.',
    boundaryScopePaths: [],
    canonicalContextPaths: MODULE_EXPERT_CANONICAL_CONTEXT_PATHS,
    allowedContextPaths: [],
    moduleRoots: [REPLICATION_ROOT],
    scopePaths: [],
    generatedScopePaths: [],
    excludedPaths: [],
    publicEntryPoints: ['nook-app/nook-platform/nook-replication/src/lib.rs'],
    authorityPaths: [PACKAGE_AUTHORITY_PATH, EXPERT_AUTHORITY_PATH],
    skillPaths: [MODULE_EXPERT_SKILL_PATH],
    validationSelectors: ['rust:test', 'rust:lint'],
  },
  {
    name: 'event_log_expert',
    description:
      'Read-only expert for nook-event-log signed history, authorization graph, projection, and storage bytes.',
    boundaryScopePaths: [],
    canonicalContextPaths: MODULE_EXPERT_CANONICAL_CONTEXT_PATHS,
    allowedContextPaths: [],
    moduleRoots: [EVENT_LOG_ROOT],
    scopePaths: [],
    generatedScopePaths: [],
    excludedPaths: [],
    publicEntryPoints: ['nook-app/nook-platform/nook-event-log/src/lib.rs'],
    authorityPaths: [PACKAGE_AUTHORITY_PATH, EXPERT_AUTHORITY_PATH],
    skillPaths: [MODULE_EXPERT_SKILL_PATH],
    validationSelectors: ['rust:test', 'rust:lint'],
  },
  {
    name: 'companion_core_expert',
    description:
      'Read-only expert for nook-companion-core extension companion policy and protocol-domain contracts.',
    boundaryScopePaths: [],
    canonicalContextPaths: MODULE_EXPERT_CANONICAL_CONTEXT_PATHS,
    allowedContextPaths: [],
    moduleRoots: [COMPANION_CORE_ROOT],
    scopePaths: [],
    generatedScopePaths: [],
    excludedPaths: [],
    publicEntryPoints: [
      'nook-app/nook-platform/nook-companion-core/src/lib.rs',
    ],
    authorityPaths: [PACKAGE_AUTHORITY_PATH, EXPERT_AUTHORITY_PATH],
    skillPaths: [MODULE_EXPERT_SKILL_PATH],
    validationSelectors: ['rust:test', 'rust:lint'],
  },
  {
    name: 'core_expert',
    description:
      'Read-only expert for nook-core vault, secrets, sync, crypto, and application-service contracts.',
    boundaryScopePaths: [],
    canonicalContextPaths: MODULE_EXPERT_CANONICAL_CONTEXT_PATHS,
    allowedContextPaths: [],
    moduleRoots: [CORE_ROOT],
    scopePaths: [],
    generatedScopePaths: [],
    excludedPaths: [],
    publicEntryPoints: ['nook-app/nook-platform/nook-core/src/lib.rs'],
    authorityPaths: [PACKAGE_AUTHORITY_PATH, EXPERT_AUTHORITY_PATH],
    skillPaths: [MODULE_EXPERT_SKILL_PATH],
    validationSelectors: ['rust:test', 'rust:lint'],
  },
  {
    name: 'web_expert',
    description:
      'Read-only expert for production Nook Svelte and TypeScript packages; excludes research and generated-binding adaptation.',
    boundaryScopePaths: [],
    canonicalContextPaths: WEB_EXPERT_CANONICAL_CONTEXT_PATHS,
    allowedContextPaths: WEB_EXPERT_ALLOWED_CONTEXT_PATHS,
    moduleRoots: [
      'nook-app/nook-web/nook-vault-sentinel',
      'nook-app/nook-web/nook-vault-simple',
      'nook-app/nook-web/nook-web-app',
      'nook-app/nook-web/nook-web-extension',
      'nook-app/nook-web/nook-web-shared',
    ],
    scopePaths: [],
    generatedScopePaths: [],
    excludedPaths: [
      RESEARCH_ROOT,
      'nook-app/nook-web/nook-web-shared/src/extension/nook-companion-wasm',
      'nook-app/nook-web/nook-web-shared/src/vault-app/lib/nook-wasm',
    ],
    publicEntryPoints: [
      'nook-app/nook-web/nook-vault-sentinel/package.json',
      'nook-app/nook-web/nook-vault-simple/package.json',
      'nook-app/nook-web/nook-web-app/package.json',
      'nook-app/nook-web/nook-web-extension/package.json',
      'nook-app/nook-web/nook-web-shared/package.json',
    ],
    authorityPaths: WEB_EXPERT_AUTHORITY_PATHS,
    skillPaths: [MODULE_EXPERT_SKILL_PATH],
    validationSelectors: ['web:check', 'web:test', 'extension:check'],
  },
];

export const MODULE_EXPERT_RESEARCH_ROOT = RESEARCH_ROOT;

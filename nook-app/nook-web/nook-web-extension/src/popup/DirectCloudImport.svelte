<script lang="ts">
  import { onMount } from 'svelte'
  import {
    OpenCompanionLauncherIntent,
    type DirectImportIntent,
  } from '../../../nook-web-shared/src/extension/companion-launcher-message'
  import { protonPassImport } from '../lib/proton-pass-import'
  import {
    extensionWasmRuntime,
    ExtensionSessionDeviceStateKind,
    type ExtensionSessionDeviceWire,
  } from '../lib/nook-wasm'
  import { ImportSession, ImportSessionStage } from './import-session'
  import {
    I18N_KEYS,
    type I18nKey,
  } from '../../../nook-web-shared/src/generated/i18n-keys'
  import { ImportInput } from '../../../nook-web-shared/src/components/import-input'
  import {
    bitwardenCloudImport,
    BitwardenCloudOutcome,
    BitwardenCloudRegion,
  } from '../lib/bitwarden-cloud-import'
  import {
    extensionLocaleCatalog,
    ExtensionTranslationRequestKind,
    type ExtensionI18n,
    type ExtensionTranslationRequest,
  } from '../lib/i18n'
  import type { PairedVaultSummary } from '../lib/paired-vaults'

  let {
    i18n,
    intent,
    vaults,
    device,
  }: {
    i18n: ExtensionI18n
    intent: DirectImportIntent
    device: ExtensionSessionDeviceWire
    vaults: PairedVaultSummary[]
  } = $props()

  const proton = $derived(
    intent === OpenCompanionLauncherIntent.ProtonPassImport,
  )
  const testId = $derived(proton ? 'proton-pass' : 'bitwarden-cloud')
  const token = new ImportInput()
  type ImportRequest = Parameters<typeof bitwardenCloudImport.run>[0]['input']
  type ImportResponse = Awaited<ReturnType<typeof bitwardenCloudImport.run>>
  type ImportedLogins = Extract<
    ImportResponse,
    { kind: BitwardenCloudOutcome.Imported }
  >
  let region = $state<ImportRequest['region']>(BitwardenCloudRegion.Us)
  let vaultStoreId = $state('')
  const clientId = new ImportInput()
  const clientSecret = new ImportInput()
  const masterPassword = new ImportInput()
  let session = $state<ImportSessionStage>(ImportSessionStage.Checking)
  let submitting = $state(false)
  const sessionRequest: ConstructorParameters<typeof ImportSession>[0] = {
    hasCurrentDevice: async () => {
      const active = await extensionWasmRuntime.extensionSessionDevice()
      return (
        active.kind === ExtensionSessionDeviceStateKind.Active &&
        active.device.deviceId === device.deviceId &&
        active.device.devicePublicKey === device.devicePublicKey &&
        active.device.deviceSigningPublicKey === device.deviceSigningPublicKey
      )
    },
    confirmed: () => {
      session = ImportSessionStage.Ready
    },
    ended: () => {
      clearFields()
      vaultStoreId = ''
      outcome = false
      session = ImportSessionStage.Ended
    },
  }
  const lifetime = new ImportSession(sessionRequest)
  onMount(() => lifetime.follow())
  let outcome = $state<ImportResponse | false>(false)
  const destination = $derived.by(() => {
    if (proton)
      return vaults.find((vault) => vault.vaultStoreId === vaultStoreId)
    const selection: Parameters<typeof bitwardenCloudImport.destination>[0] = {
      vaults,
      vaultStoreId,
    }
    return bitwardenCloudImport.destination(selection)
  })

  $effect(() => {
    if (vaultStoreId && !destination) lifetime.end()
  })

  function t(key: I18nKey): string {
    return i18n.t(extensionLocaleCatalog.plainExtensionTranslation(key))
  }

  function clearFields(): void {
    token.clear()
    clientId.clear()
    clientSecret.clear()
    masterPassword.clear()
  }

  function cancel(): void {
    lifetime.end()
    window.close()
  }

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault()
    if (session !== ImportSessionStage.Ready || !destination || submitting)
      return
    submitting = true
    outcome = false
    try {
      if (proton) {
        const request: Parameters<typeof protonPassImport.run>[0]['input'] = {
          vaultStoreId: destination.vaultStoreId,
          token: token.take(),
        }
        const submission: Parameters<typeof protonPassImport.run>[0] = {
          input: request,
          signal: lifetime.signal,
        }
        const result = await protonPassImport.run(submission)
        if (!lifetime.signal.aborted) outcome = result
        return
      }
      const request: ImportRequest = {
        region,
        vaultStoreId: destination.vaultStoreId,
        clientId: clientId.take(),
        clientSecret: clientSecret.take(),
        masterPassword: masterPassword.take(),
      }
      const submission: Parameters<typeof bitwardenCloudImport.run>[0] = {
        input: request,
        signal: lifetime.signal,
      }
      const result = await bitwardenCloudImport.run(submission)
      if (!lifetime.signal.aborted) outcome = result
    } catch {
      if (!lifetime.signal.aborted)
        outcome = { kind: BitwardenCloudOutcome.Rejected }
    } finally {
      submitting = false
    }
  }

  function importedMessage(count: number): string {
    const request: ExtensionTranslationRequest = {
      kind: ExtensionTranslationRequestKind.WithReplacements,
      key: proton
        ? I18N_KEYS.DirectImportProtonPassComplete
        : I18N_KEYS.ExtensionBitwardenCloudComplete,
      replacements: { count: String(count) },
    }
    return i18n.t(request)
  }

  function skippedMessage(result: ImportedLogins): string {
    if (proton) {
      const request: ExtensionTranslationRequest = {
        kind: ExtensionTranslationRequestKind.WithReplacements,
        key: I18N_KEYS.DirectImportProtonPassSkipped,
        replacements: {
          duplicates: String(result.skippedDuplicates),
          deleted: String(result.skippedDeleted),
          unsupported: String(result.skippedUnsupported),
        },
      }
      return i18n.t(request)
    }
    const request: ExtensionTranslationRequest = {
      kind: ExtensionTranslationRequestKind.WithReplacements,
      key: I18N_KEYS.ExtensionBitwardenCloudSkipped,
      replacements: {
        duplicates: String(result.skippedDuplicates),
        organization: String(result.skippedOrganization),
        deleted: String(result.skippedDeleted),
        unsupported: String(result.skippedUnsupported),
      },
    }
    return i18n.t(request)
  }
</script>

<main class="device-setup">
  <h1>
    {t(
      proton
        ? I18N_KEYS.DirectImportProtonPassTitle
        : I18N_KEYS.ExtensionBitwardenCloudTitle,
    )}
  </h1>
  <p class="companion-description">
    {t(
      proton
        ? I18N_KEYS.DirectImportProtonPassDescription
        : I18N_KEYS.ExtensionBitwardenCloudDescription,
    )}
  </p>
  {#if session === ImportSessionStage.Ended}
    <p role="status" data-testid={`${testId}-session-ended`}>
      {t(I18N_KEYS.DirectImportSessionEnded)}
    </p>
    <button type="button" onclick={() => window.location.reload()}
      >{t(I18N_KEYS.DirectImportRestart)}</button
    >
  {:else if session === ImportSessionStage.Ready && vaults.length === 0}
    <p role="status">{t(I18N_KEYS.DirectImportNoVault)}</p>
  {:else if session === ImportSessionStage.Ready}
    <form autocomplete="off" onsubmit={submit} data-testid={`${testId}-form`}>
      {#if proton}
        <label>
          {t(I18N_KEYS.DirectImportProtonPassToken)}
          <input
            type="password"
            required
            disabled={submitting}
            autocomplete="off"
            spellcheck="false"
            {@attach token.attach}
            aria-describedby="proton-pass-token-hint"
            data-testid="proton-pass-token"
          />
        </label>
        <p class="companion-description" id="proton-pass-token-hint">
          {t(I18N_KEYS.DirectImportProtonPassTokenHint)}
        </p>
        <a
          href="https://proton.me/support/pass-access-tokens"
          target="_blank"
          rel="noreferrer"
        >
          {t(I18N_KEYS.DirectImportProtonPassHelp)}
        </a>
      {:else}
        <fieldset class="region" disabled={submitting}>
          <legend>{t(I18N_KEYS.ExtensionBitwardenCloudRegion)}</legend>
          <label class="choice">
            <input
              type="radio"
              name="region"
              value={BitwardenCloudRegion.Us}
              bind:group={region}
              data-testid="bitwarden-cloud-region-us"
            />
            {t(I18N_KEYS.ExtensionBitwardenCloudRegionUs)}
          </label>
          <label class="choice">
            <input
              type="radio"
              name="region"
              value={BitwardenCloudRegion.Eu}
              bind:group={region}
              data-testid="bitwarden-cloud-region-eu"
            />
            {t(I18N_KEYS.ExtensionBitwardenCloudRegionEu)}
          </label>
        </fieldset>
        <div>
          <a
            href={bitwardenCloudImport.keysUrl(region)}
            target="_blank"
            rel="noopener noreferrer"
            data-testid="bitwarden-cloud-open-keys"
            >{t(I18N_KEYS.ExtensionBitwardenCloudKeyHelp)}</a
          >
          <p class="companion-description">
            {t(I18N_KEYS.ExtensionBitwardenCloudKeyInstructions)}
          </p>
        </div>
        <label>
          {t(I18N_KEYS.ExtensionBitwardenCloudClientId)}
          <input
            type="text"
            required
            disabled={submitting}
            autocomplete="off"
            spellcheck="false"
            {@attach clientId.attach}
            data-testid="bitwarden-cloud-client-id"
          />
        </label>
        <label>
          {t(I18N_KEYS.ExtensionBitwardenCloudClientSecret)}
          <input
            type="password"
            required
            disabled={submitting}
            autocomplete="off"
            {@attach clientSecret.attach}
            data-testid="bitwarden-cloud-client-secret"
          />
        </label>
        <label>
          {t(I18N_KEYS.ExtensionBitwardenCloudMasterPassword)}
          <input
            type="password"
            required
            disabled={submitting}
            autocomplete="off"
            {@attach masterPassword.attach}
            aria-describedby="master-password-hint"
            data-testid="bitwarden-cloud-master-password"
          />
        </label>
        <p class="companion-description" id="master-password-hint">
          {t(I18N_KEYS.ExtensionBitwardenCloudMasterPasswordHint)}
        </p>
      {/if}
      {#if !proton && vaults.length === 1 && destination}
        <div class="companion-description">
          {t(I18N_KEYS.DirectImportDestination)}
          <strong data-testid={`${testId}-destination`}
            >{destination.vaultName ||
              t(I18N_KEYS.LoginVaultPickerUnnamed)}</strong
          >
        </div>
      {:else if proton || vaults.length > 1}
        <fieldset disabled={submitting}>
          <legend>{t(I18N_KEYS.DirectImportDestination)}</legend>
          {#each vaults as vault (vault.vaultStoreId)}
            <label class="choice">
              <input
                type="radio"
                name="destination"
                value={vault.vaultStoreId}
                bind:group={vaultStoreId}
                required
                data-testid={`${testId}-destination`}
              />
              {vault.vaultName || t(I18N_KEYS.LoginVaultPickerUnnamed)}
            </label>
          {/each}
        </fieldset>
      {/if}
      <button
        type="submit"
        disabled={!destination || submitting}
        data-testid={`${testId}-submit`}
      >
        {submitting
          ? t(
              proton
                ? I18N_KEYS.DirectImportProtonPassProgress
                : I18N_KEYS.ExtensionBitwardenCloudProgress,
            )
          : t(
              proton
                ? I18N_KEYS.DirectImportProtonPassSubmit
                : I18N_KEYS.ExtensionBitwardenCloudSubmit,
            )}
      </button>
      <button
        type="button"
        class="secondary-button"
        disabled={submitting}
        onclick={cancel}
      >
        {t(I18N_KEYS.CommonCancel)}
      </button>
    </form>
  {/if}
  {#if session === ImportSessionStage.Ready && outcome && outcome.kind === BitwardenCloudOutcome.Imported}
    <div
      role="status"
      data-testid={`${testId}-result`}
      data-imported={outcome.imported}
      data-skipped-duplicates={outcome.skippedDuplicates}
    >
      <p>
        {outcome.imported === 0
          ? t(
              proton
                ? I18N_KEYS.DirectImportProtonPassNoneImported
                : I18N_KEYS.ExtensionBitwardenCloudNoneImported,
            )
          : importedMessage(outcome.imported)}
      </p>
      <p>{skippedMessage(outcome)}</p>
    </div>
  {:else if session === ImportSessionStage.Ready && outcome && !proton && outcome.kind === BitwardenCloudOutcome.UnsupportedEncryption}
    <p role="alert" class="error-message" data-testid={`${testId}-error`}>
      {t(I18N_KEYS.ExtensionBitwardenCloudUnsupportedEncryption)}
    </p>
  {:else if session === ImportSessionStage.Ready && outcome}
    <p role="alert" class="error-message" data-testid={`${testId}-error`}>
      {t(
        proton
          ? I18N_KEYS.DirectImportProtonPassFailed
          : I18N_KEYS.ExtensionBitwardenCloudFailed,
      )}
    </p>
  {/if}
</main>

<style>
  form {
    display: grid;
    gap: 14px;
  }
  fieldset {
    display: grid;
    gap: 8px;
    margin: 0;
    padding: 10px 12px;
    border: 1px solid var(--border);
  }
  legend {
    padding: 0 4px;
  }
  .region {
    display: flex;
    flex-wrap: wrap;
    gap: 8px 16px;
  }
  strong {
    display: block;
    color: var(--foreground);
    overflow-wrap: anywhere;
  }
  .choice {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .choice input {
    width: auto;
    min-height: 0;
  }
  a {
    color: var(--foreground);
  }
</style>

<script lang="ts">
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { formatFileSize } from '../vault/file-size'
  import { ChevronDown, KeyRound, RefreshCw } from '@lucide/svelte'
  import { Button } from '$lib/components/ui/button'
  import { Checkbox } from '$lib/components/ui/checkbox'
  import { Input, InputOwnership } from '$lib/components/ui/input'
  import { Label } from '$lib/components/ui/label'
  import { Textarea } from '$lib/components/ui/textarea'
  import ConcealedInput from './ConcealedInput.svelte'
  import { SecretType, type PasswordGenerationOptions } from '$lib/nook'
  import type { VaultState } from '$lib/vault.svelte'
  import MarkdownEditor from '../MarkdownEditor.svelte'
  import SeedPhraseGrid from '../SeedPhraseGrid.svelte'
  import type { SecretFormState } from './secret-form-state.svelte'

  let {
    vault,
    state,
    selectedType,
    onGeneratePassword,
  }: {
    vault: VaultState
    state: SecretFormState
    selectedType: SecretType
    onGeneratePassword: (options: PasswordGenerationOptions) => string
  } = $props()

  /** Must match `FILE_ATTACHMENT_MAX_BYTES` in nook-core. */
  const FILE_ATTACHMENT_MAX_BYTES = 1_048_576

  function bytesToBase64(bytes: Uint8Array): string {
    let binary = ''
    const chunk = 0x8000
    for (let offset = 0; offset < bytes.length; offset += chunk) {
      binary += String.fromCharCode(...bytes.subarray(offset, offset + chunk))
    }
    return btoa(binary)
  }

  async function handleFileSelected(event: Event) {
    const input = event.currentTarget
    if (!(input instanceof HTMLInputElement)) return
    const file = input.files?.[0]
    state.fileInputError = ''
    if (!file) return
    if (file.size === 0) {
      state.fileInputError = vault.t(I18N_KEYS.AddSecretFileEmpty)
      input.value = ''
      return
    }
    if (file.size > FILE_ATTACHMENT_MAX_BYTES) {
      const translationRequest: Parameters<typeof vault.t>[0] = {
        key: I18N_KEYS.AddSecretFileTooLarge,
        replacements: {
          max: formatFileSize(FILE_ATTACHMENT_MAX_BYTES),
        },
      }
      state.fileInputError = vault.t(translationRequest)
      input.value = ''
      return
    }
    const buffer = new Uint8Array(await file.arrayBuffer())
    state.fileName = file.name
    state.fileMimeType = file.type || 'application/octet-stream'
    state.fileSizeBytes = buffer.byteLength
    state.fileContentBase64 = bytesToBase64(buffer)
    if (!state.fileTitle.trim()) {
      state.fileTitle = file.name
    }
  }

  function generatePassword() {
    // Preserve the public boolean wire contract; Rust owns character-set policy.
    const onGeneratePasswordArgs: Parameters<typeof onGeneratePassword>[0] = {
      length: state.generationLength,
      lowercase: state.generationLowercase,
      uppercase: state.generationUppercase,
      numbers: state.generationNumbers,
      symbols: state.generationSymbols,
    }
    state.password = onGeneratePassword(onGeneratePasswordArgs)
  }
</script>

{#if selectedType === SecretType.Login || selectedType === SecretType.ApiKey}
  <div class="space-y-1.5">
    <Label for="secret-label">{vault.t(I18N_KEYS.AddSecretWebsiteLabel)}</Label>
    <Input
      id="secret-label"
      type="text"
      data-testid="secret-label"
      bind:value={state.websiteUrl}
      placeholder={vault.t(I18N_KEYS.AddSecretPlaceholderWebsite)}
      required={selectedType === SecretType.Login}
    />
    {#if selectedType === SecretType.ApiKey}
      <p class="text-xs text-muted-foreground text-pretty">
        {vault.t(I18N_KEYS.AddSecretApiKeyWebsiteHint)}
      </p>
    {/if}
  </div>
{/if}

{#if selectedType === SecretType.Login}
  <div class="grid grid-cols-1 gap-4 sm:grid-cols-2">
    <div class="space-y-1.5">
      <Label for="login-username">
        {vault.t(I18N_KEYS.VaultFieldsUsername)}
      </Label>
      <Input
        id="login-username"
        data-testid="login-username"
        bind:value={state.username}
        autocomplete="username"
        required
      />
    </div>
    <div class="space-y-1.5">
      <Label for="secret-value">{vault.t(I18N_KEYS.VaultFieldsPassword)}</Label>
      <ConcealedInput
        {vault}
        id="secret-value"
        toggleTestId="toggle-password-visibility"
        bind:shown={state.showPasswordValue}
        bind:value={state.password}
        autocomplete="new-password"
        required
        class="py-2"
      />
    </div>
  </div>
  <div class="space-y-1.5">
    <Label for="login-notes">{vault.t(I18N_KEYS.AddSecretNotesLabel)}</Label>
    <Textarea
      id="login-notes"
      data-testid="login-notes"
      bind:value={state.notes}
      rows={3}
    />
  </div>

  <div class="nk-list">
    <Button
      variant="plain"
      type="button"
      class="flex w-full items-center justify-between px-4 py-3 text-sm font-medium text-muted-foreground hover:text-foreground"
      data-testid="password-generator-toggle"
      aria-expanded={state.showPasswordOptions}
      onclick={() => (state.showPasswordOptions = !state.showPasswordOptions)}
    >
      <span class="inline-flex items-center gap-2">
        <KeyRound class="size-4" />
        {vault.t(I18N_KEYS.AddSecretGeneratePassword)}
      </span>
      <ChevronDown
        class="size-4 transition-transform {state.showPasswordOptions
          ? 'rotate-180'
          : ''}"
      />
    </Button>
    {#if state.showPasswordOptions}
      <div
        class="space-y-3 border-t border-border/35 px-4 py-3 sm:border-border"
      >
        <div class="flex items-center gap-3">
          <Label
            variant="plain"
            class="text-xs text-muted-foreground"
            for="password-length"
          >
            {vault.t(I18N_KEYS.AddSecretLength)}
          </Label>
          <input
            id="password-length"
            type="range"
            min="8"
            max="64"
            bind:value={state.generationLength}
            class="h-11 min-w-0 flex-1 accent-primary"
          />
          <span class="w-6 text-right text-xs">{state.generationLength}</span>
        </div>
        <div class="grid grid-cols-2 gap-x-2 text-sm sm:grid-cols-4 [&>label]:flex [&>label]:min-h-11 [&>label]:items-center [&>label]:gap-2">
          <Label variant="plain">
            <Checkbox bind:checked={state.generationLowercase} /> a-z
          </Label>
          <Label variant="plain">
            <Checkbox bind:checked={state.generationUppercase} /> A-Z
          </Label>
          <Label variant="plain">
            <Checkbox bind:checked={state.generationNumbers} /> 0-9
          </Label>
          <Label variant="plain">
            <Checkbox bind:checked={state.generationSymbols} />
            {vault.t(I18N_KEYS.AddSecretSymbols)}
          </Label>
        </div>
        <Button
          type="button"
          variant="outline"
          size="sm"
          class="h-auto min-h-11 w-full whitespace-normal"
          data-testid="generate-password-btn"
          onclick={generatePassword}
        >
          <RefreshCw class="size-3.5" />
          {vault.t(I18N_KEYS.AddSecretGenerateBtn)}
        </Button>
      </div>
    {/if}
  </div>
{:else if selectedType === SecretType.ApiKey}
  <div class="space-y-1.5">
    <Label for="secret-value">{vault.t(I18N_KEYS.VaultFieldsKey)}</Label>
    <Textarea
      id="secret-value"
      data-testid="secret-value"
      bind:value={state.apiKey}
      rows={4}
      placeholder={vault.t(I18N_KEYS.AddSecretPlaceholderKey)}
      required
      spellcheck="false"
      class="font-mono"
    />
  </div>
  <div class="space-y-1.5">
    <Label for="api-key-expiration">
      {vault.t(I18N_KEYS.VaultFieldsExpiresAt)}
    </Label>
    <Input
      id="api-key-expiration"
      type="date"
      data-testid="api-key-expiration"
      bind:value={state.expiresAt}
    />
  </div>
{:else if selectedType === SecretType.SeedPhrase}
  <div class="space-y-1.5">
    <Label for="secret-label">{vault.t(I18N_KEYS.VaultFieldsAccount)}</Label>
    <Input
      id="secret-label"
      data-testid="secret-label"
      bind:value={state.accountName}
      placeholder={vault.t(I18N_KEYS.AddSecretPlaceholderAccount)}
      required
    />
  </div>
  <div class="space-y-1.5 max-sm:[&_.grid]:grid-cols-2">
    <span class="nk-field-label">{vault.t(I18N_KEYS.VaultTypesSeedPhrase)}</span
    >
    <SeedPhraseGrid
      {vault}
      bind:value={state.seedPhrase}
      bind:valid={state.seedPhraseValid}
    />
  </div>
{:else if selectedType === SecretType.Authenticator}
  <div class="grid grid-cols-1 gap-4 sm:grid-cols-2">
    <div class="space-y-1.5">
      <Label for="authenticator-issuer">
        {vault.t(I18N_KEYS.VaultFieldsIssuer)}
      </Label>
      <Input
        id="authenticator-issuer"
        data-testid="authenticator-issuer"
        bind:value={state.authenticatorIssuer}
        placeholder={vault.t(I18N_KEYS.AddSecretPlaceholderIssuer)}
      />
    </div>
    <div class="space-y-1.5">
      <Label for="authenticator-account">
        {vault.t(I18N_KEYS.VaultFieldsAccount)}
      </Label>
      <Input
        id="authenticator-account"
        data-testid="authenticator-account"
        bind:value={state.authenticatorAccount}
        placeholder={vault.t(
          I18N_KEYS.AddSecretPlaceholderAuthenticatorAccount,
        )}
      />
    </div>
  </div>
  <div class="space-y-1.5">
    <Label for="authenticator-website">
      {vault.t(I18N_KEYS.VaultFieldsWebsite)}
    </Label>
    <Input
      id="authenticator-website"
      type="text"
      data-testid="authenticator-website"
      bind:value={state.websiteUrl}
      placeholder={vault.t(I18N_KEYS.AddSecretPlaceholderAuthenticatorWebsite)}
    />
    <p class="text-xs text-muted-foreground text-pretty">
      {vault.t(I18N_KEYS.AddSecretAuthenticatorWebsiteHint)}
    </p>
  </div>
  <div class="space-y-1.5">
    <Label for="authenticator-secret">
      {vault.t(I18N_KEYS.VaultFieldsAuthenticatorSecret)}
    </Label>
    <Textarea
      id="authenticator-secret"
      data-testid="authenticator-secret"
      bind:value={state.authenticatorSecret}
      rows={3}
      required
      spellcheck="false"
      placeholder={vault.t(I18N_KEYS.AddSecretPlaceholderAuthenticatorSecret)}
      class="font-mono"
    />
    <p class="text-xs text-muted-foreground text-pretty">
      {vault.t(I18N_KEYS.AddSecretAuthenticatorSecretHint)}
    </p>
  </div>
{:else if selectedType === SecretType.CreditCard}
  <div class="space-y-1.5">
    <Label for="secret-label">{vault.t(I18N_KEYS.VaultFieldsTitle)}</Label>
    <Input
      id="secret-label"
      type="text"
      data-testid="secret-label"
      bind:value={state.cardTitle}
      placeholder={vault.t(I18N_KEYS.AddSecretPlaceholderTitle)}
      required
    />
  </div>
  <div class="space-y-1.5">
    <Label for="credit-card-cardholder">
      {vault.t(I18N_KEYS.VaultFieldsCardholderName)}
    </Label>
    <Input
      id="credit-card-cardholder"
      type="text"
      data-testid="credit-card-cardholder"
      bind:value={state.cardholderName}
      placeholder={vault.t(I18N_KEYS.AddSecretPlaceholderCardholder)}
      autocomplete="cc-name"
    />
  </div>
  <div class="space-y-1.5">
    <Label for="credit-card-number">
      {vault.t(I18N_KEYS.VaultFieldsCardNumber)}
    </Label>
    <ConcealedInput
      {vault}
      id="credit-card-number"
      toggleTestId="toggle-card-number-visibility"
      bind:shown={state.showCardNumber}
      bind:value={state.cardNumber}
      placeholder={vault.t(I18N_KEYS.AddSecretPlaceholderCardNumber)}
      autocomplete="cc-number"
      inputmode="numeric"
      required
      spellcheck="false"
      class="py-2 font-mono"
    />
  </div>
  <div class="grid grid-cols-1 gap-4 sm:grid-cols-3">
    <div class="space-y-1.5 sm:col-span-2">
      <span class="nk-field-label"
        >{vault.t(I18N_KEYS.VaultFieldsExpiration)}</span
      >
      <div class="grid grid-cols-2 gap-3">
        <Input
          id="credit-card-exp-month"
          type="text"
          data-testid="credit-card-exp-month"
          bind:value={state.expirationMonth}
          placeholder={vault.t(I18N_KEYS.AddSecretPlaceholderExpirationMonth)}
          aria-label={vault.t(I18N_KEYS.AddSecretPlaceholderExpirationMonth)}
          autocomplete="cc-exp-month"
          inputmode="numeric"
          maxlength={2}
        />
        <Input
          id="credit-card-exp-year"
          type="text"
          data-testid="credit-card-exp-year"
          bind:value={state.expirationYear}
          placeholder={vault.t(I18N_KEYS.AddSecretPlaceholderExpirationYear)}
          aria-label={vault.t(I18N_KEYS.AddSecretPlaceholderExpirationYear)}
          autocomplete="cc-exp-year"
          inputmode="numeric"
          maxlength={4}
        />
      </div>
    </div>
    <div class="space-y-1.5">
      <Label for="credit-card-cvv">{vault.t(I18N_KEYS.VaultFieldsCvv)}</Label>
      <ConcealedInput
        {vault}
        id="credit-card-cvv"
        toggleTestId="toggle-cvv-visibility"
        bind:shown={state.showCvv}
        bind:value={state.cardCvv}
        placeholder={vault.t(I18N_KEYS.AddSecretPlaceholderCvv)}
        autocomplete="cc-csc"
        inputmode="numeric"
        spellcheck="false"
        class="py-2 font-mono"
      />
    </div>
  </div>
  <div class="space-y-1.5">
    <Label for="credit-card-notes">
      {vault.t(I18N_KEYS.AddSecretNotesLabel)}
    </Label>
    <Textarea
      id="credit-card-notes"
      data-testid="credit-card-notes"
      bind:value={state.cardNotes}
      rows={3}
      placeholder={vault.t(I18N_KEYS.AddSecretPlaceholderNotes)}
    />
  </div>
{:else if selectedType === SecretType.FileAttachment}
  <div class="space-y-1.5">
    <Label for="file-attachment-title">
      {vault.t(I18N_KEYS.VaultFieldsTitle)}
    </Label>
    <Input
      id="file-attachment-title"
      data-testid="file-attachment-title"
      bind:value={state.fileTitle}
      placeholder={vault.t(I18N_KEYS.AddSecretPlaceholderFileTitle)}
    />
  </div>
  <div class="space-y-1.5">
    <Label for="file-attachment-input">
      {vault.t(I18N_KEYS.VaultFieldsFile)}
    </Label>
    <Input
      variant="plain"
      ownership={InputOwnership.DOM}
      id="file-attachment-input"
      type="file"
      data-testid="file-attachment-input"
      onchange={(event: Event) => void handleFileSelected(event)}
      class="flex w-full rounded-none border border-input bg-background px-3 py-2 text-sm file:mr-3 file:rounded-none file:border-0 file:bg-muted file:px-3 file:py-1.5 file:text-sm file:font-medium focus:outline-hidden focus:border-foreground/40 focus:ring-2 focus:ring-ring"
    />
    <p class="text-xs text-muted-foreground text-pretty">
      {(() => {
        const translationRequest2: Parameters<typeof vault.t>[0] = {
          key: I18N_KEYS.AddSecretFileAttachmentHint,
          replacements: {
            max: formatFileSize(FILE_ATTACHMENT_MAX_BYTES),
          },
        }
        return vault.t(translationRequest2)
      })()}
    </p>
    {#if state.fileInputError}
      <p
        class="text-sm text-destructive"
        role="alert"
        data-testid="file-attachment-error"
      >
        {state.fileInputError}
      </p>
    {/if}
    {#if state.fileName}
      <div
        class="nk-banner px-3 py-2 text-xs"
        data-testid="file-attachment-selected"
      >
        <p class="truncate font-medium text-foreground">{state.fileName}</p>
        <p class="mt-0.5 text-muted-foreground">
          {formatFileSize(state.fileSizeBytes)}
          {#if state.fileMimeType}
            · {state.fileMimeType}
          {/if}
        </p>
      </div>
    {/if}
  </div>
{:else}
  <div class="shrink-0 space-y-1.5">
    <Label for="secret-label">{vault.t(I18N_KEYS.VaultFieldsTitle)}</Label>
    <Input
      id="secret-label"
      data-testid="secret-label"
      bind:value={state.noteTitle}
      placeholder={vault.t(I18N_KEYS.AddSecretPlaceholderTitle)}
      required
    />
  </div>
  <div class="flex min-h-48 min-w-0 max-w-full flex-1 flex-col gap-1.5">
    <Label
      variant="plain"
      class="shrink-0 text-xs font-medium"
      for="secure-note-body"
    >
      {vault.t(I18N_KEYS.VaultFieldsNote)}
      <span class="text-muted-foreground">
        ({vault.t(I18N_KEYS.AddSecretMarkdownSupport)})
      </span>
    </Label>
    <MarkdownEditor
      {vault}
      bind:value={state.noteBody}
      placeholder={vault.t(I18N_KEYS.AddSecretPlaceholderNote)}
    />
  </div>
{/if}

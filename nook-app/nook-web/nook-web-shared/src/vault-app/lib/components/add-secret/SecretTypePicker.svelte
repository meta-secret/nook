<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { ChevronRight } from '@lucide/svelte'
  import type { SecretCategory } from '$app-wasm'
  import { SecretType } from '$lib/nook'
  import type { VaultState } from '$lib/vault.svelte'
  import { VaultSections } from '$lib/vault/secret-sections'
  import { SecretTypePresentation } from '../vault/secret-item-view'

  let {
    vault,
    section,
    onSelect,
  }: {
    vault: VaultState
    /** Only this vault section's types are offered. */
    section: SecretCategory
    onSelect: (type: SecretType) => void
  } = $props()

  const entries = $derived(VaultSections.definition(section).types)

  function descriptionKey(type: SecretType): string {
    switch (type) {
      case SecretType.Login:
        return I18N_KEYS.AddSecretWebsiteAccountDesc
      case SecretType.Authenticator:
        return I18N_KEYS.AddSecretAuthenticatorDesc
      case SecretType.ApiKey:
        return I18N_KEYS.AddSecretTokenDesc
      case SecretType.SeedPhrase:
        return I18N_KEYS.AddSecretBip39Desc
      case SecretType.SecureNote:
        return I18N_KEYS.AddSecretPrivateTextDesc
      case SecretType.CreditCard:
        return I18N_KEYS.AddSecretCreditCardDesc
      case SecretType.FileAttachment:
        return I18N_KEYS.AddSecretFileAttachmentDesc
      case SecretType.Passkey:
        return I18N_KEYS.AddSecretPasskeyDesc
      case SecretType.Person:
        return I18N_KEYS.AddSecretPersonDesc
      case SecretType.Address:
        return I18N_KEYS.AddSecretAddressDesc
      case SecretType.IdentityDocument:
        return I18N_KEYS.AddSecretIdentityDocumentDesc
      case SecretType.InternationalAccount:
        return I18N_KEYS.AddSecretInternationalAccountDesc
      case SecretType.DomesticAccount:
        return I18N_KEYS.AddSecretDomesticAccountDesc
    }
  }
</script>

<div class="space-y-3 pb-[env(safe-area-inset-bottom)] sm:space-y-5">
  <div class="space-y-1">
    <h3 class="text-base font-semibold text-foreground">
      {vault.t(I18N_KEYS.AddSecretWhatSaving)}
    </h3>
    <p class="text-sm text-muted-foreground text-pretty">
      {vault.t(I18N_KEYS.AddSecretChooseTypeDesc)}
    </p>
  </div>
  <div
    class="grid grid-cols-1 gap-1.5 sm:grid-cols-2 sm:gap-2"
    data-testid="item-type-picker"
  >
    {#each entries as entry (entry.type)}
      {@const Icon = SecretTypePresentation.icon(entry.type)}
      <Button
        variant="plain"
        type="button"
        class="nk-frame-nick nk-frame-interactive flex min-h-16 items-center gap-2.5 px-3 py-2 text-start focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring sm:min-h-20 sm:gap-3 sm:px-4 sm:py-3"
        data-testid={`item-type-${entry.testId}`}
        onclick={() => onSelect(entry.type)}
      >
        <div
          class="flex size-9 shrink-0 items-center justify-center border border-border text-foreground sm:size-10"
        >
          <Icon class="size-5" />
        </div>
        <span class="min-w-0 flex-1">
          <span class="block text-sm font-semibold text-foreground"
            >{vault.t(entry.labelKey)}</span
          >
          <span class="mt-0.5 block text-xs text-muted-foreground"
            >{vault.t(descriptionKey(entry.type))}</span
          >
        </span>
        <ChevronRight
          class="nk-action-arrow size-4"
          aria-hidden="true"
        />
      </Button>
    {/each}
  </div>
</div>

<script lang="ts">
  import { ArrowRight, BookOpen, ChevronDown, Contact, Dices, Ellipsis, KeyRound, ShieldCheck, Vault } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'

  let { vault }: { vault: VaultState } = $props()

  const features = [
    {
      title: I18N_KEYS.IdentityProtectionExtensionSaveTitle,
      detail: I18N_KEYS.IdentityProtectionExtensionSaveDetail,
      source: Contact,
      result: Vault,
    },
    {
      title: I18N_KEYS.IdentityProtectionExtensionGenerateTitle,
      detail: I18N_KEYS.IdentityProtectionExtensionGenerateDetail,
      source: Dices,
      result: Ellipsis,
    },
    {
      title: I18N_KEYS.IdentityProtectionExtensionPasskeyTitle,
      detail: I18N_KEYS.IdentityProtectionExtensionPasskeyDetail,
      source: KeyRound,
      result: ShieldCheck,
    },
  ]
</script>

<details class="min-w-0 border-t border-border">
  <summary class="flex min-h-11 cursor-pointer list-none items-center gap-2 rounded text-sm font-medium text-foreground hover:underline focus-visible:outline-2 focus-visible:outline-ring">
    <BookOpen class="size-4 shrink-0" aria-hidden="true" />
    <span>{vault.t(I18N_KEYS.IdentityProtectionExtensionMoreTitle)}</span>
    <ChevronDown class="indicator ms-auto size-4 shrink-0" aria-hidden="true" />
  </summary>
  <div>
    {#each features as feature (feature.title)}
      <figure class="feature">
        <div class="diagram" aria-hidden="true">
          <feature.source class="size-4" />
          <ArrowRight class="size-3 opacity-60" />
          <feature.result class="size-4" />
        </div>
        <figcaption class="grid min-w-0 content-center gap-0.5">
          <h5 class="text-sm font-semibold text-foreground">{vault.t(feature.title)}</h5>
          <p class="text-xs leading-snug text-muted-foreground">{vault.t(feature.detail)}</p>
        </figcaption>
      </figure>
    {/each}
  </div>
</details>

<style>
  summary::-webkit-details-marker { display: none; }
  details[open] :global(.indicator) { transform: rotate(180deg); }
  .feature {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    align-items: center;
    gap: 0.75rem;
    padding-block: 0.5rem;
    overflow-wrap: anywhere;
  }
  .feature + .feature { border-top: 1px solid var(--border); }
  .diagram {
    display: flex;
    align-items: center;
    gap: 0.125rem;
    padding: 0.375rem;
    border: 1px solid var(--border);
    border-radius: 0.375rem;
    background: var(--muted);
    color: var(--muted-foreground);
  }
</style>

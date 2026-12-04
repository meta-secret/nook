<!-- Local illustration only. No form, credentials, browser APIs or extension calls. -->
<script lang="ts">
  import { ArrowRight, Check, Fingerprint, KeyRound, Lock, PanelsTopLeft, Save, UserRound, Vault, WandSparkles } from '@lucide/svelte'
  import NookIcon from '$web-shared/components/NookIcon.svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'

  let { vault }: { vault: VaultState } = $props()

  const examples = [
    {
      id: 'autofill',
      icon: WandSparkles,
      label: I18N_KEYS.IdentityProtectionPreviewAutofill,
      result: I18N_KEYS.IdentityProtectionExampleAutofill,
    },
    {
      id: 'save',
      icon: Save,
      label: I18N_KEYS.IdentityProtectionPreviewSave,
      result: I18N_KEYS.IdentityProtectionExampleSave,
    },
    {
      id: 'passkey',
      icon: Fingerprint,
      label: I18N_KEYS.IdentityProtectionPreviewPasskey,
      result: I18N_KEYS.IdentityProtectionExamplePasskey,
    },
  ] as const
  let selected = $state.raw<(typeof examples)[number]>(examples[0])
</script>

<div class="preview" data-testid="identity-protection-preview">
  <div class="choices" role="group" aria-label={vault.t(I18N_KEYS.IdentityProtectionPreview)}>
    {#each examples as example (example.id)}
      <button
        type="button"
        aria-pressed={selected.id === example.id}
        data-testid={`identity-protection-preview-${example.id}`}
        onclick={() => (selected = example)}
      >
        <example.icon class="size-4 shrink-0" aria-hidden="true" />
        {vault.t(example.label)}
      </button>
    {/each}
  </div>
  <div class="sample" role="status" aria-atomic="true" data-testid="identity-protection-example">
    <div class="address">
      <span class="inline-flex items-center gap-1.5">
        <Lock class="size-3" aria-hidden="true" />
        {vault.t(I18N_KEYS.IdentityProtectionExampleSite)}
      </span>
      <span class="text-xs text-muted-foreground">{vault.t(I18N_KEYS.IdentityProtectionPreview)}</span>
    </div>
    <div class="illustration" data-example={selected.id}>
      {#if selected.id === 'autofill'}
        <div class="fields">
          <div class="field">
            <UserRound class="size-3.5 shrink-0" aria-hidden="true" />
            <span class="min-w-0 flex-1">{vault.t(I18N_KEYS.IdentityProtectionExampleAccount)}</span>
            {@render mark()}
          </div>
          <div class="field">
            <KeyRound class="size-3.5 shrink-0" aria-hidden="true" />
            <span class="flex-1 tracking-wider">••••••••</span>
            {@render mark()}
          </div>
        </div>
      {:else if selected.id === 'save'}
        <div class="transfer">
          <span><PanelsTopLeft class="size-6" />{vault.t(I18N_KEYS.IdentityProtectionExampleSite)}</span>
          <ArrowRight class="size-5 shrink-0" aria-hidden="true" />
          <span><Vault class="size-6" />{vault.t(I18N_KEYS.ExtensionManifestDefaultTitle)}</span>
        </div>
      {:else}
        <div class="passkey">
          <Fingerprint class="size-7 shrink-0" aria-hidden="true" />
          <span class="grid min-w-0">
            <strong>{vault.t(I18N_KEYS.VaultTypesPasskey)}</strong>
            {vault.t(I18N_KEYS.IdentityProtectionExampleAccount)}
          </span>
          <Check class="size-4 shrink-0" aria-hidden="true" />
        </div>
      {/if}
      <span class="result">
        <Check class="size-3.5 shrink-0" aria-hidden="true" />
        {vault.t(selected.result)}
      </span>
    </div>
  </div>
</div>

{#snippet mark()}
  <NookIcon src="/nook-logo-dark-transparent.png" alt="" class="size-5 shrink-0" />
{/snippet}

<style>
  .preview {
    container-type: inline-size;
    border: 1px solid var(--border);
    background: var(--background);
    font-size: 0.8125rem;
    overflow-wrap: anywhere;
  }
  .choices {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    border-bottom: 1px solid var(--border);
  }
  .choices button {
    display: flex;
    min-height: 2.75rem;
    align-items: center;
    justify-content: center;
    gap: 0.375rem;
    padding: 0.375rem;
    font-weight: 500;
    color: var(--muted-foreground);
    cursor: pointer;
  }
  .choices button:hover {
    background: var(--accent);
  }
  .choices button[aria-pressed='true'] {
    background: var(--card);
    box-shadow: inset 0 -2px var(--foreground);
    color: var(--foreground);
  }
  .choices button:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: -3px;
  }
  .address, .field, .passkey, .transfer, .result {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }
  .address {
    justify-content: space-between;
    background: var(--card);
    border-bottom: 1px solid var(--border);
    padding: 0.375rem 0.75rem;
    font: 500 0.75rem var(--font-mono);
  }
  .illustration {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 0.85fr);
    align-items: center;
    gap: 0.875rem;
    padding: 0.75rem;
  }
  .fields {
    display: grid;
    gap: 0.25rem;
  }
  .field, .passkey {
    background: var(--card);
    border: 1px solid var(--border);
    padding: 0.25rem 0.5rem;
    font-size: 0.75rem;
  }
  .passkey, .transfer {
    justify-content: center;
    min-height: 4rem;
  }
  .transfer span {
    display: grid;
    justify-items: center;
    gap: 0.25rem;
    font-size: 0.75rem;
  }
  .result {
    color: var(--muted-foreground);
  }
  @container (width < 30rem) {
    .illustration {
      grid-template-columns: minmax(0, 1fr);
      gap: 0.5rem;
    }
    .choices button {
      flex-direction: column;
    }
  }
  @container (width < 22rem) {
    .choices {
      grid-template-columns: 1fr;
    }
    .choices button {
      flex-direction: row;
      justify-content: start;
      padding-inline: 0.75rem;
    }
    .choices button[aria-pressed='true'] {
      box-shadow: inset 2px 0 var(--foreground);
    }

  }
</style>

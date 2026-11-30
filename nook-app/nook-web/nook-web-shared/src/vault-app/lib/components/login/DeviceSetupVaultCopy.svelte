<script lang="ts">
  import { KeyRound } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'

  let {
    vault,
    vaultName,
    caption,
  }: {
    vault: VaultState
    vaultName?: string
    caption?: string
  } = $props()
</script>

<div class="vault-copy">
  <span class="stamp"
    ><KeyRound size={32} strokeWidth={1.7} aria-hidden="true" /></span
  >
  <div class="copy-label">
    <strong
      >{vaultName?.trim() ||
        vault.t(I18N_KEYS.FirstRunGuidePersonalVault)}</strong
    >
    {#if caption}<span>{caption}</span>{/if}
  </div>
</div>

<style>
  .vault-copy {
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 0.75rem;
  }
  .stamp {
    display: grid;
    flex: none;
    place-items: center;
    width: 2.75rem;
    aspect-ratio: 1;
    color: var(--setup-ink, var(--foreground));
  }
  .copy-label {
    display: grid;
    gap: 0.2rem;
    font-size: 0.875rem;
    color: var(--setup-quiet, var(--muted-foreground));
    overflow-wrap: anywhere;
  }
  strong {
    color: var(--setup-ink, var(--foreground));
    font-size: 1rem;
    line-height: 1.25;
  }
</style>

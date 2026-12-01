<script lang="ts">
  import { ArrowRight, Check } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'

  let {
    vault,
    creatingVault = false,
  }: {
    vault: VaultState
    creatingVault?: boolean
  } = $props()
</script>

<ol
  class="local-progress"
  role="list"
  data-testid="local-setup-progress"
  aria-label={vault.t(I18N_KEYS.FirstRunGuideLocalAccess)}
>
  <li aria-current={creatingVault ? 'false' : 'step'}>
    {#if creatingVault}<Check size={14} aria-hidden="true" />{/if}
    <span>{vault.t(I18N_KEYS.FirstRunGuideProtectDevice)}</span>
    {#if creatingVault}<span class="sr-only">
        ({vault.t(I18N_KEYS.FirstRunGuideComplete)})</span
      >{/if}
  </li>
  <li aria-current={creatingVault ? 'step' : 'false'}>
    <ArrowRight size={13} strokeWidth={1.5} aria-hidden="true" />
    <span>{vault.t(I18N_KEYS.FirstRunVaultCreate)}</span>
  </li>
</ol>

<style>
  .local-progress,
  .local-progress li {
    display: flex;
    align-items: center;
  }
  .local-progress {
    width: 100%;
    gap: 0.5rem;
    list-style: none;
    color: var(--setup-quiet);
    font-size: 0.8125rem;
    line-height: 1.35;
  }
  li {
    min-width: 0;
    gap: 0.4rem;
  }
  li :global(svg) {
    flex: none;
    color: var(--setup-quiet);
  }
  li[aria-current='step'] {
    color: var(--setup-ink);
    font-weight: 650;
  }
</style>

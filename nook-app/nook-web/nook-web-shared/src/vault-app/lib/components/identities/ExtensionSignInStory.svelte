<script lang="ts">
  import { ArrowRight, CircleCheck, Globe, MousePointerClick } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'

  let { vault }: { vault: VaultState } = $props()

  const moments = [
    { icon: Globe, label: I18N_KEYS.IdentityProtectionExtensionVisitSite },
    { icon: MousePointerClick, label: I18N_KEYS.IdentityProtectionExtensionChooseSignIn },
    { icon: CircleCheck, label: I18N_KEYS.IdentityProtectionExtensionSignedIn },
  ]
</script>

<div class="story">
  <ol class="moments" aria-label={vault.t(I18N_KEYS.IdentityProtectionExtensionWhy)}>
    {#each moments as moment, index (moment.label)}
      <li class="moment">
        <span class="symbol" aria-hidden="true"><moment.icon class="size-5" /></span>
        <span class="label">{vault.t(moment.label)}</span>
        {#if index < moments.length - 1}
          <span class="connection" aria-hidden="true"><ArrowRight class="size-3.5" /></span>
        {/if}
      </li>
    {/each}
  </ol>
</div>

<style>
  .story {
    container-type: inline-size;
  }
  .moments {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 0.875rem;
  }
  .moment {
    position: relative;
    display: grid;
    align-content: start;
    justify-items: start;
    gap: 0.375rem;
  }
  .symbol {
    display: grid;
    place-items: center;
    width: 2.25rem;
    height: 2.25rem;
    border-radius: 50%;
    background: var(--muted);
    color: var(--foreground);
  }
  .moment:last-child .symbol {
    color: var(--success);
  }
  .label {
    font-size: 0.8125rem;
    line-height: 1.3;
    overflow-wrap: anywhere;
  }
  .connection {
    position: absolute;
    inset: 0 0 auto 2.625rem;
    height: 2.25rem;
    display: flex;
    align-items: center;
    color: var(--muted-foreground);
  }
  .connection::before {
    content: '';
    flex: 1;
    border-top: 1px solid var(--border);
  }
  @container (width < 18rem) {
    .moments { grid-template-columns: 1fr; gap: 0.875rem; }
    .moment { grid-template-columns: 2.25rem minmax(0, 1fr); align-items: center; gap: 0.625rem; }
    .connection { inset: auto auto -0.875rem 0; height: 0.875rem; width: 2.25rem; justify-content: center; }
    .connection::before { display: none; }
    .connection :global(svg) { transform: rotate(90deg); }
  }
</style>

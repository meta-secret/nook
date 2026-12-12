<script lang="ts">
  import { ChevronRight, ShieldAlert } from '@lucide/svelte'
  import { NookIdentityNudge, type NookIdentityHealth } from '$app-wasm'
  import { Button } from '$lib/components/ui/button'
  import type { VaultState } from '$lib/vault.svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { offersBrowserExtension } from './protection-step'
  import { IdentityCardLabels } from './identity-card-labels'

  let { vault, health, id, open, disabled, onclick }: {
    vault: VaultState
    health: NookIdentityHealth
    id: string
    open: boolean
    disabled: boolean
    onclick: () => void
  } = $props()

  const labels = $derived(new IdentityCardLabels(vault))

  const nudge = {
    [NookIdentityNudge.Quiet]: 'quiet',
    [NookIdentityNudge.Suggest]: 'suggest',
    [NookIdentityNudge.Urge]: 'urge',
  } satisfies Record<NookIdentityNudge, string>
  const urgent = $derived(health.nudge === NookIdentityNudge.Urge)
</script>

<section class="border-t border-border px-2 py-2">
  <Button
    variant="vault-row"
    class={{ 'bg-destructive/5': urgent, 'setup-row': !urgent }}
    {id}
    data-testid="identity-protection-toggle"
    data-nudge={nudge[health.nudge]}
    aria-expanded={open}
    {...open ? { 'aria-current': 'true' } : {}}
    {disabled}
    {onclick}
  >
    <span
      class={['nk-vault-icon', {
        'border-destructive/40 text-destructive': urgent,
        'setup-shield': !urgent,
      }]}
      aria-hidden="true"
    >
      <ShieldAlert class="size-4" />
    </span>
    <span class="flex min-w-0 flex-1 flex-col">
      <span class="wrap-anywhere whitespace-normal text-[0.9375rem] font-medium">
        {vault.t(I18N_KEYS.IdentityProtectionRowTitle)}
      </span>
      <span
        class={['wrap-anywhere whitespace-normal text-xs', {
          'text-destructive': urgent,
          'setup-progress': !urgent,
        }]}
        data-testid="identity-protection-row-detail"
      >
        {labels.progress(health)} <span aria-hidden="true">·</span>
        {#if offersBrowserExtension(health)}
          {vault.t(I18N_KEYS.IdentityProtectionRowBenefitExtension)}
        {:else}
          {vault.t(I18N_KEYS.IdentityProtectionRowBenefit)}
        {/if}
      </span>
    </span>
    <ChevronRight class="size-4 flex-none text-muted-foreground" aria-hidden="true" />
  </Button>
</section>

<style>
  section > :global(.setup-row) {
    --setup-orange: #e75f00;
    --setup-progress: #ad4100;
    background: color-mix(in srgb, var(--setup-orange) 6%, var(--card));
  }
  :global(.dark) section > :global(.setup-row) {
    --setup-orange: #ff7800;
    --setup-progress: #ff9c48;
  }
  section > :global(.setup-row[aria-expanded='true']),
  section > :global(.setup-row:hover:enabled) {
    background: color-mix(in srgb, var(--setup-orange) 12%, var(--card));
  }
  section > :global(.setup-row[aria-expanded='true']) {
    box-shadow: inset 2px 0 var(--setup-orange);
  }
  .setup-shield {
    color: var(--setup-orange);
  }
  .setup-progress {
    color: var(--setup-progress);
  }
</style>

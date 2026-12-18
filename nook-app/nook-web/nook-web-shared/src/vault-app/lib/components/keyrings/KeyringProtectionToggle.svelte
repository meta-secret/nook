<script lang="ts">
  import { ChevronRight, ShieldAlert, Shield } from '@lucide/svelte'
  import { NookKeyringNudge, type NookKeyringHealth } from '$app-wasm'
  import { Button } from '$lib/components/ui/button'
  import type { VaultState } from '$lib/vault.svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { offersBrowserExtension } from './protection-step'
  import { KeyringCardLabels } from './keyring-card-labels'

  let { vault, health, id, open, disabled, onclick }: {
    vault: VaultState
    health: NookKeyringHealth
    id: string
    open: boolean
    disabled: boolean
    onclick: () => void
  } = $props()

  const labels = $derived(new KeyringCardLabels(vault))

  const nudge = {
    [NookKeyringNudge.Quiet]: 'quiet',
    [NookKeyringNudge.Suggest]: 'suggest',
    [NookKeyringNudge.Urge]: 'urge',
  } satisfies Record<NookKeyringNudge, string>
  const urgent = $derived(health.nudge === NookKeyringNudge.Urge)
</script>

<section class="border-t border-border px-2 py-2">
  <Button
    variant="vault-row"
    class={{ 'bg-destructive/5': urgent, 'bg-muted': open && !urgent }}
    {id}
    data-testid="keyring-protection-toggle"
    data-nudge={nudge[health.nudge]}
    aria-expanded={open}
    {...open ? { 'aria-current': 'true' } : {}}
    {disabled}
    {onclick}
  >
    <span
      class={['nk-vault-icon', {
        'border-destructive/40 text-destructive': urgent,
        'text-muted-foreground': !urgent,
      }]}
      aria-hidden="true"
    >
      {#if urgent}<ShieldAlert class="size-4" />{:else}<Shield class="size-4" />{/if}
    </span>
    <span class="flex min-w-0 flex-1 flex-col">
      <span class="wrap-anywhere whitespace-normal text-[0.9375rem] font-medium">
        {vault.t(I18N_KEYS.IdentityProtectionRowTitle)}
      </span>
      <span
        class={['wrap-anywhere whitespace-normal text-xs', {
          'text-destructive': urgent,
          'text-muted-foreground': !urgent,
        }]}
        data-testid="keyring-protection-row-detail"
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

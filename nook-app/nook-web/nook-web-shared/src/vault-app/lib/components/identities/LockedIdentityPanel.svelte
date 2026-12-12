<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import { ArrowRight } from '@lucide/svelte'
  import { DeviceProtectionStatus } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import KeyringTipArt from './KeyringTipArt.svelte'

  let { vault }: { vault: VaultState } = $props()

  const heading = $props.id()
  // A keyring can have several members. Only describe this browser's method.
  const tip = $derived.by(() => {
    switch (vault.deviceProtectionStatus) {
      case DeviceProtectionStatus.Pin:
        return { title: I18N_KEYS.WorkspaceTipPinTitle, body: I18N_KEYS.WorkspaceTipPin }
      case DeviceProtectionStatus.Passkey:
        return { title: I18N_KEYS.WorkspaceTipPasskeyTitle, body: I18N_KEYS.WorkspaceTipPasskey }
      case DeviceProtectionStatus.Loading:
      case DeviceProtectionStatus.Missing:
      case DeviceProtectionStatus.Plaintext:
      case DeviceProtectionStatus.PinSetup:
      case DeviceProtectionStatus.Unlocked:
      case DeviceProtectionStatus.Error:
        return { title: I18N_KEYS.WorkspaceTipProfileTitle, body: I18N_KEYS.WorkspaceTipProfile }
    }
  })
</script>

<section
  class="nk-identity-card-panel nk-frame-tab min-w-0"
  aria-labelledby={heading}
  data-testid="identity-card-locked"
>
  <h2 id={heading} class="text-xl font-semibold leading-tight tracking-tight text-balance">
    {vault.t(tip.title)}
  </h2>
  <p class="max-w-[49ch] text-sm leading-relaxed text-pretty text-muted-foreground">
    {vault.t(tip.body)}
  </p>
  <Button
    variant="plain"
    class="group inline-flex min-h-11 items-center gap-2 justify-self-start text-sm font-medium text-primary underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring"
    data-testid="identity-tip-help"
    onclick={() => vault.openHelp()}
  >
    {vault.t(I18N_KEYS.WorkspaceTipOpenHelp)}
    <ArrowRight class="size-4" aria-hidden="true" />
  </Button>
  <div class="art" data-testid="identity-tip-art" aria-hidden="true">
    <KeyringTipArt passkey={vault.deviceProtectionStatus === DeviceProtectionStatus.Passkey} />
  </div>
</section>

<style>
  section {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 11.25rem;
    grid-template-rows: auto auto auto;
    gap: 0.625rem 1.5rem;
    padding: 1.625rem 1.75rem;
  }
  h2 {
    align-self: end;
  }
  section > :global(button) {
    align-self: start;
  }
  .art {
    grid-column: 2;
    grid-row: 1 / 4;
    align-self: center;
    aspect-ratio: 180 / 155;
  }
  @media (width < 40rem) {
    section {
      grid-template-columns: minmax(0, 1fr) 5.5rem;
      gap: 0.5rem 1rem;
      padding: 1rem 1.25rem 0.75rem;
    }
    h2 {
      align-self: center;
      font-size: 1.125rem;
      overflow-wrap: anywhere;
    }
    .art {
      grid-row: 1;
    }
    p,
    section > :global(button) {
      grid-column: 1 / -1;
    }
  }
</style>

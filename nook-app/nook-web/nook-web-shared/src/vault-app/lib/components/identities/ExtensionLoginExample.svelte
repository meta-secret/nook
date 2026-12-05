<script lang="ts">
  import { Globe, KeyRound, Lock, UserRound } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'

  let { vault }: { vault: VaultState } = $props()
</script>

<figure class="grid min-w-0 gap-2">
  <div
    aria-hidden="true"
    class="overflow-hidden rounded-lg border border-border bg-background"
  >
    <div class="flex flex-wrap items-center gap-x-2 border-b border-border bg-muted/50 px-3 py-1.5 text-xs text-muted-foreground">
      <Globe class="size-3.5 shrink-0" />
      <span>{vault.t(I18N_KEYS.IdentityProtectionExtensionExampleSite)}</span>
      <bdi class="ms-auto font-mono">example.org</bdi>
    </div>
    <div class="example-body">
      <div class="grid min-w-0 content-center gap-1.5 text-xs text-muted-foreground">
        <span class="example-field"><UserRound />{vault.t(I18N_KEYS.VaultFieldsUsername)}</span>
        <span class="example-field"><Lock />{vault.t(I18N_KEYS.VaultFieldsPassword)}</span>
      </div>
      <div class="grid min-w-0 content-center gap-1 rounded-md border border-border bg-card p-2.5 text-xs">
        <span class="flex items-center gap-1.5 font-semibold"><KeyRound class="size-3.5 shrink-0" />{vault.t(I18N_KEYS.ExtensionWidgetPilotLabel)}</span>
        <span class="text-muted-foreground">{vault.t(I18N_KEYS.ExtensionWidgetLoginTitle)}</span>
        <span class="w-fit rounded bg-secondary px-2 py-0.5 font-medium text-secondary-foreground">{vault.t(I18N_KEYS.ExtensionWidgetContinue)}</span>
      </div>
    </div>
  </div>
  <figcaption class="text-xs leading-relaxed text-muted-foreground">
    {vault.t(I18N_KEYS.IdentityProtectionExtensionExampleDetail)}
  </figcaption>
</figure>

<style>
  .example-body {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(8rem, 100%), 1fr));
    gap: .625rem;
    padding: .625rem;
    overflow-wrap: anywhere;
  }
  .example-field {
    display: flex;
    align-items: center;
    gap: .375rem;
    padding: .375rem .5rem;
    border: 1px solid var(--border);
    border-radius: .375rem;
  }
  .example-field :global(svg) { width: .875rem; height: .875rem; flex: none; }
</style>

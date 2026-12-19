<!-- The same directory projection and recovery controls as the full workspace. -->
<script lang="ts">
  import { ShieldCheck, Smartphone } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import { VaultWorkspaceActions } from '$lib/vault/ui'
  import { Button } from '$lib/components/ui/button'
  import KeyringKeysPage from '../keyring-control/KeyringKeysPage.svelte'

  let { vault, keyringName, onAddDevice }: {
    vault: VaultState
    keyringName: string
    onAddDevice: () => void
  } = $props()

  const title = $derived.by(() => {
    const request: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.WorkspaceMobileKeysTitle,
      replacements: { name: keyringName },
    }
    return vault.t(request)
  })
</script>

<section class="grid min-w-0 grid-cols-1 gap-5 px-4 pt-4 pb-6" data-testid="mobile-keys">
  <header class="grid gap-2">
    <p class="nk-label">{vault.t(I18N_KEYS.WorkspaceNavShortKeys)}</p>
    <h1 class="text-2xl leading-tight font-semibold tracking-tight wrap-anywhere">{title}</h1>
  </header>
  <div class="flex flex-wrap gap-2">
    <Button class="min-h-11 flex-auto gap-2 whitespace-normal" data-testid="mobile-check-access" onclick={() => new VaultWorkspaceActions(vault).openAccessCheck()}>
      <ShieldCheck class="size-4 shrink-0" aria-hidden="true" />
      {vault.t(I18N_KEYS.AccessCheckOpen)}
    </Button>
    <Button variant="outline" class="min-h-11 flex-auto gap-2 whitespace-normal" data-testid="mobile-keys-add-device" onclick={onAddDevice}>
      <Smartphone class="size-4 shrink-0" aria-hidden="true" />
      {vault.t(I18N_KEYS.IdentityHealthDeviceCta)}
    </Button>
  </div>
  <KeyringKeysPage {vault} />
</section>

<style>
  section :global([data-testid="keyring-keys-list"]) {
    margin-inline-start: 0.75rem;
    padding-inline-start: 1rem;
    border-inline-start: 1px solid var(--border);
  }
  section :global([data-testid="keyring-key"]) {
    position: relative;
    min-width: 0;
    background: var(--card);
  }
  section :global([data-testid="keyring-key"])::before {
    content: '';
    position: absolute;
    inset-inline-end: 100%;
    top: 2rem;
    width: 1rem;
    border-block-start: 1px solid var(--border);
  }
  section :global([data-testid="keyring-key"] .nk-tag) {
    max-width: 100%;
    white-space: normal;
    overflow-wrap: anywhere;
  }
</style>

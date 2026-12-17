<!--
The last step for a new keyring created on a sync provider: its first vault
exists, and the provider signed in to during setup connects now, without
another sign-in. Once it syncs, the keyrings open. A connection that fails
can be tried again, or left for the Sync page.
-->
<script lang="ts">
  import { WelcomeHeader } from '$lib/components/app/welcome-header.svelte'
  import { RefreshCw } from '@lucide/svelte'
  import { untrack } from 'svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { Button } from '$lib/components/ui/button'
  import FirstRunMilestone from './FirstRunMilestone.svelte'
  import type { VaultState } from '$lib/vault.svelte'
  import { FirstRunActions } from '$lib/vault/first-run'
  import { FirstRunSyncSource } from '$lib/vault/state/ui.svelte'

  const header = WelcomeHeader.current()

  let {
    vault,
    onDone,
  }: {
    vault: VaultState
    /** Leave setup for the keyrings. */
    onDone: () => void
  } = $props()

  const actions = $derived(new FirstRunActions(vault))
  let connecting = $state(true)
  const title = $derived.by(() => {
    switch (actions.syncSource()) {
      case FirstRunSyncSource.GoogleDrive:
        return I18N_KEYS.FirstRunConnectTitle
      case FirstRunSyncSource.S3:
        return I18N_KEYS.FirstRunConnectTitleS3
    }
  })

  async function connect(): Promise<void> {
    connecting = true
    try {
      if (await actions.connectProvider()) onDone()
    } finally {
      connecting = false
    }
  }

  untrack(() => void connect())
</script>

<section
  class="setup-page mx-auto flex w-full max-w-md flex-col gap-5 py-4 sm:py-10"
  {@attach header?.attach}
  data-testid="first-run-connect-step"
>
  <FirstRunMilestone label={vault.t(I18N_KEYS.FirstRunVaultReady)} />

  <div class="mt-auto space-y-2">
    <h1
      class="text-[1.75rem] leading-tight font-semibold tracking-[-0.02em] text-foreground"
    >
      {vault.t(title)}
    </h1>
  </div>

  {#if connecting}
    <p
      class="flex items-center gap-2 text-sm text-muted-foreground"
      role="status"
      data-testid="first-run-connecting"
    >
      <RefreshCw class="size-4 animate-spin motion-reduce:animate-none" aria-hidden="true" />
      {vault.t(I18N_KEYS.AuthStorageSyncConnecting)}
    </p>
  {:else}
    {#if vault.errorMsg}
      <p class="text-xs text-destructive" role="alert">{vault.errorMsg}</p>
    {/if}
    <div class="grid gap-2 sm:grid-cols-2">
      <Button
        type="button"
        class="min-h-12 whitespace-normal"
        data-testid="first-run-connect-retry"
        onclick={() => void connect()}
      >
        {vault.t(I18N_KEYS.FirstRunConnectRetry)}
      </Button>
      <Button
        type="button"
        class="min-h-12 whitespace-normal"
        variant="ghost"
        data-testid="first-run-connect-skip"
        onclick={() => {
          vault.cancelProviderSetup()
          onDone()
        }}
      >
        {vault.t(I18N_KEYS.FirstRunConnectSkip)}
      </Button>
    </div>
  {/if}
</section>

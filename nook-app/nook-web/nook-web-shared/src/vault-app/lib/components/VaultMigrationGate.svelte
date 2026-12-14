<script lang="ts">
  import { simpleReleaseArchive } from '$lib/app/release-archive'
  import { CopyState } from '$lib/app/migration-presentation'
  import { Effect } from 'effect'
  import {
    SimpleVaultMigrationStatus,
    migrate_simple_vault_generation,
  } from '$app-wasm'
  import { Button } from '$lib/components/ui/button'
  import type {
    BOOTSTRAP_MESSAGES,
    BootstrapLocale,
  } from '../../../generated/bootstrap-messages'

  let {
    messages,
    status,
  }: {
    status: Exclude<
      SimpleVaultMigrationStatus,
      SimpleVaultMigrationStatus.Ready
    >
    messages: (typeof BOOTSTRAP_MESSAGES)[BootstrapLocale]
  } = $props()

  const archiveAvailable = simpleReleaseArchive.available()

  let copyState = $state(CopyState.Offered)

  function postpone() {
    copyState = CopyState.Postponed
  }

  async function copyGeneration(): Promise<void> {
    if (
      copyState === CopyState.Copying ||
      status !== SimpleVaultMigrationStatus.MigrationRequired
    )
      return
    copyState = CopyState.Copying
    const upgrade = Effect.tryPromise(() => migrate_simple_vault_generation())
    const completed = await Effect.runPromise(Effect.isSuccess(upgrade))
    if (completed) window.location.reload()
    else copyState = CopyState.Failed
  }
</script>

<main
  class="grid min-h-svh place-items-center bg-background p-6"
  data-testid="vault-migration-gate"
>
  <section aria-labelledby="upgrade-title" class="min-w-0 w-full max-w-md space-y-5">
    <h1 id="upgrade-title" class="text-2xl font-semibold tracking-tight">
      {status === SimpleVaultMigrationStatus.Retired
        ? messages.migrationRetiredTitle
        : status === SimpleVaultMigrationStatus.MigrationRequired
          ? messages.migrationTitle
          : messages.migrationEarlierTitle}
    </h1>
    {#if status === SimpleVaultMigrationStatus.MigrationRequired}
      <p class="text-foreground">{messages.migrationDescription}</p>
      <p class="text-sm text-muted-foreground">{messages.migrationRetained}</p>
    {:else if status === SimpleVaultMigrationStatus.PendingOutbox}
      <p class="text-sm font-medium">{messages.migrationSyncPending}</p>
    {:else if status === SimpleVaultMigrationStatus.Retired}
      <p class="text-sm font-medium">{messages.migrationRetired}</p>
    {/if}
    {#if copyState === CopyState.Failed}
      <p role="alert" class="text-sm text-destructive">
        {messages.migrationFailed}
      </p>
    {/if}
    <div class="flex flex-wrap items-center gap-4">
      {#if status === SimpleVaultMigrationStatus.MigrationRequired}
        <Button
          class="h-auto min-h-11 max-w-full whitespace-normal"
          disabled={copyState === CopyState.Copying}
          onclick={copyGeneration}
        >
          {messages.migrationUpgrade}
        </Button>
        {#if copyState === CopyState.Offered}
          <Button
            variant="outline"
            class="min-h-11"
            onclick={postpone}
          >
            {messages.migrationLater}
          </Button>
        {/if}
      {/if}
      {#if status === SimpleVaultMigrationStatus.Retired}
        <a
          class="inline-flex min-h-11 items-center text-sm font-medium underline underline-offset-4"
          href="/">{messages.migrationCurrentRelease}</a
        >
      {:else if copyState !== CopyState.Copying}
        <a
          class="inline-flex min-h-11 items-center text-sm font-medium underline underline-offset-4"
          href={simpleReleaseArchive.href}>{messages.migrationReleases}</a>
        {#await archiveAvailable then available}
          {#if !available}
            <p class="text-sm text-muted-foreground">{messages.migrationArchiveUnavailable}</p>
          {/if}
        {/await}
      {/if}
    </div>
    <p role="status" class="text-sm text-muted-foreground">
      {#if copyState === CopyState.Copying}
        {messages.migrationWorking}
      {:else if copyState === CopyState.Postponed}
        {messages.migrationPostponed}
      {/if}
    </p>
  </section>
</main>

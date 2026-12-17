<script lang="ts">
  import { CleanupState } from '$lib/app/migration-presentation'
  import { Effect } from 'effect'
  import {
    clean_simple_vault_generations,
    simple_vault_can_clean_generations,
  } from '$app-wasm'
  import type { VaultState } from '$lib/vault.svelte'
  import { Button } from '$lib/components/ui/button'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'

  let { vault }: { vault: VaultState } = $props()
  const availability = Effect.runPromise(
    Effect.result(
      Effect.tryPromise(() => simple_vault_can_clean_generations()),
    ),
  )

  let state = $state(CleanupState.Available)

  async function clean(): Promise<void> {
    if (state !== CleanupState.Confirming) return
    state = CleanupState.Removing
    const removed = await Effect.runPromise(
      Effect.isSuccess(
        Effect.tryPromise(() => clean_simple_vault_generations()),
      ),
    )
    if (removed) {
      state = CleanupState.Completed
      vault.showSuccess(vault.t(I18N_KEYS.VaultMigrationCleanupComplete))
    } else {
      state = CleanupState.Available
      vault.errorMsg = vault.t(I18N_KEYS.VaultMigrationCleanupFailed)
    }
  }
</script>

{#await availability then available}
  {#if available._tag === 'Failure'}
    <p role="alert" class="py-4 text-sm text-destructive">
      {vault.t(I18N_KEYS.VaultMigrationCleanupUnavailable)}
    </p>
  {:else if available.success && state !== CleanupState.Completed}
    <section class="grid grid-cols-1 gap-3 py-6" aria-labelledby="cleanup-title">
      <h2 id="cleanup-title" class="text-base font-semibold">
        {vault.t(I18N_KEYS.VaultMigrationCleanupTitle)}
      </h2>
      <p class="text-sm text-muted-foreground">
        {vault.t(I18N_KEYS.VaultMigrationCleanupDescription)}
      </p>
      {#if state === CleanupState.Available}
        <Button
          variant="outline"
          class="h-auto min-h-11 max-w-full justify-self-start whitespace-normal"
          onclick={() => (state = CleanupState.Confirming)}
          >{vault.t(I18N_KEYS.VaultMigrationCleanupAction)}</Button
        >
      {:else}
        <div class="nk-banner grid grid-cols-1 gap-3 border-l-destructive p-4">
          <p class="text-sm">
            {vault.t(I18N_KEYS.VaultMigrationCleanupConfirm)}
          </p>
          <div class="flex flex-wrap gap-2">
            <Button
              variant="destructive"
              class="h-auto min-h-11 max-w-full whitespace-normal"
              disabled={state === CleanupState.Removing}
              onclick={clean}
              >{vault.t(I18N_KEYS.VaultMigrationCleanupAction)}</Button
            >
            <Button
              variant="outline"
              class="h-auto min-h-11 max-w-full whitespace-normal"
              disabled={state === CleanupState.Removing}
              onclick={() => (state = CleanupState.Available)}
              >{vault.t(I18N_KEYS.CommonCancel)}</Button
            >
          </div>
        </div>
      {/if}
    </section>
  {/if}
{/await}

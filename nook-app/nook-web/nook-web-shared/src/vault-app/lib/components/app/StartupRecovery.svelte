<script lang="ts">
  import type { NookAppLocale } from '$app-wasm'
  import { RecoveryView, simpleReleaseArchive } from '$lib/app/release-archive'
  import { ReleaseMessages } from '$lib/app/release-messages'
  import { Button } from '$lib/components/ui/button'
  import { I18N_KEYS as K } from '../../../../generated/i18n-keys'
  import ReleaseActions from './ReleaseActions.svelte'

  let {
    locale,
    view,
  }: {
    locale: NookAppLocale
    view: RecoveryView.FailedCheck | RecoveryView.Consent | RecoveryView.Pending
  } = $props()
  const t = $derived(new ReleaseMessages(locale).translate)
  const observation = simpleReleaseArchive.startupReport()
  const kinds = simpleReleaseArchive.compatibilityKinds
</script>

<div class="w-full min-w-0 space-y-2 text-sm">
  <div aria-live="polite" aria-atomic="true" class="grid min-w-0 gap-3">
    {#await observation}
      <p>{t(K.CompatibilityChecking)}</p>
    {:then result}
      {#if result._tag === 'Failure'}
        <p>{t(K.CompatibilityUnavailable)}</p>
      {:else}
        {@const report = result.success}
        {#each report.groups as group (group.format)}
          <div class="min-w-0 space-y-2">
            {#if report.groups.length > 1}
              <h2 class="font-semibold text-foreground">
                {#if group.format === kinds.baseline}
                  {t(K.CompatibilityBaseline)}
                {:else if group.format === kinds.isolated}
                  {t(K.CompatibilityIsolated)}
                {/if}
              </h2>
            {/if}
            <ReleaseActions guidance={group.guidance} {report} {view} {t} />
          </div>
        {:else}
          <p>
            {#if report.inventoryComplete}
              {t(K.CompatibilityEmpty)}
            {:else}
              {t(K.CompatibilityUnavailable)}
            {/if}
          </p>
        {/each}
        {#if report.groups.length && !report.inventoryComplete}
          <p>{t(K.CompatibilityPartial)}</p>
        {/if}
        {#if !report.catalogAvailable}
          <p>{t(K.VaultMigrationArchiveUnavailable)}</p>
        {:else if view === RecoveryView.FailedCheck && report.groups.some((group) => 'release' in group.guidance.directReader)}
          <p class="text-muted-foreground">{t(K.CompatibilityFormatOnly)}</p>
        {/if}
      {/if}
    {/await}
  </div>
  <div
    class="flex flex-wrap items-center gap-x-4 gap-y-2"
    class:justify-center={view === RecoveryView.FailedCheck}
  >
    {#if view === RecoveryView.FailedCheck}
      <Button
        variant="outline"
        class="h-auto min-h-11 max-w-full whitespace-normal text-foreground"
        onclick={() => window.location.reload()}
        >{t(K.CompatibilityRecheck)}</Button
      >
    {/if}
    <a
      href={simpleReleaseArchive.localizedHref(locale)}
      referrerpolicy="no-referrer"
      class="inline-flex min-h-11 items-center font-medium text-foreground underline underline-offset-4 focus-visible:outline-2 focus-visible:outline-ring"
      >{t(K.CompatibilityBrowseReleases)}</a
    >
  </div>
</div>

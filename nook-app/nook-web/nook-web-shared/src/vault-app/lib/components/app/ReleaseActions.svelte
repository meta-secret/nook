<script lang="ts">
  import {
    RecoveryView,
    type CompatibilityGroup,
    type CompatibilityReport,
  } from '$lib/app/release-archive'
  import { buttonVariants } from '$lib/components/ui/button'
  import { ApplicationPath } from '$lib/runtime/routes'
  import type { CatalogTranslationRequest } from '$lib/vault/translation'
  import { I18N_KEYS as K } from '../../../../generated/i18n-keys'

  let {
    guidance,
    report,
    view,
    t,
  }: {
    guidance: CompatibilityGroup['guidance']
    report: CompatibilityReport
    view: RecoveryView
    t: (request: CatalogTranslationRequest) => string
  } = $props()

  const reader = $derived(guidance.directReader)
  const migration = $derived(guidance.migration)
  const linkStyle =
    'h-auto min-h-11 max-w-full whitespace-normal text-center [overflow-wrap:anywhere]'
  const primary: Parameters<typeof buttonVariants>[0] = { class: linkStyle }
  const secondary: Parameters<typeof buttonVariants>[0] = {
    variant: 'outline',
    class: linkStyle,
  }
  const readerStyle = $derived.by(() => {
    switch (view) {
      case RecoveryView.Consent:
        return buttonVariants(secondary)
      case RecoveryView.Pending:
      case RecoveryView.FailedCheck:
      case RecoveryView.Releases:
        return buttonVariants(primary)
    }
  })
</script>

<div class="grid min-w-0 gap-2 text-sm text-foreground">
  {#if 'release' in reader}
    {@const label: CatalogTranslationRequest = {
      key: K.CompatibilityGuideOpenTag,
      replacements: { tag: reader.release.tag },
    }}
    <a
      class={readerStyle}
      href={reader.release.path}
      referrerpolicy="no-referrer"
      data-testid="matching-reader">{t(label)}</a
    >
  {:else if report.catalogAvailable}
    <p>{t(K.CompatibilityGuideNoMatch)}</p>
  {:else if view === RecoveryView.Releases}
    <p>{t(K.CompatibilityCatalogUnavailable)}</p>
  {/if}
  {#if view === RecoveryView.FailedCheck || view === RecoveryView.Releases}
    {#if 'release' in migration}
      {@const label: CatalogTranslationRequest = {
        key: K.CompatibilityReviewMigrationTag,
        replacements: { tag: migration.release.tag },
      }}
      <a
        class={buttonVariants(secondary)}
        href={migration.release.path}
        referrerpolicy="no-referrer"
        data-testid="migration-reader">{t(label)}</a
      >
      <p class="text-muted-foreground">
        {t(K.CompatibilityMigrationReviewNote)}
      </p>
    {:else if 'version' in migration && view === RecoveryView.Releases}
      <a
        class={buttonVariants(secondary)}
        href={ApplicationPath.current.link('/')}
        referrerpolicy="no-referrer"
        data-testid="migration-reader"
        >{t(K.CompatibilityReviewMigrationCurrent)}</a
      >
      <p class="text-muted-foreground">
        {t(K.CompatibilityMigrationReviewNote)}
      </p>
    {:else if report.catalogAvailable}
      <p class="text-muted-foreground">
        {t(K.CompatibilityMigrationUnavailable)}
      </p>
    {/if}
  {/if}
</div>

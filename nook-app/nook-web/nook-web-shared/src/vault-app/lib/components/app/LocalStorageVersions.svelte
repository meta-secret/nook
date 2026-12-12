<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import { Label } from '$lib/components/ui/label'
  import { KeyRound, RotateCw, Vault } from '@lucide/svelte'
  import ReleaseCompatibility from './ReleaseCompatibility.svelte'
  import {
    DeviceCheckPhase,
    StorageObservationStatus,
    simpleReleaseArchive,
    type CompatibilityGroup,
    type DeviceCheck,
  } from '$lib/app/release-archive'
  import type { CatalogTranslationRequest } from '$lib/vault/translation'
  import { I18N_KEYS as K, type I18nKey } from '../../../../generated/i18n-keys'

  let {
    check,
    oncheck,
    onselect,
    onbrowse,
    t,
  }: {
    check: DeviceCheck
    oncheck: () => void
    onselect: (selection: number) => void
    onbrowse: () => void
    t: (request: CatalogTranslationRequest) => string
  } = $props()
  const selectedGroup = $derived(
    check.phase === DeviceCheckPhase.Complete &&
      check.report.groups[check.selection],
  )
  const copyKinds = simpleReleaseArchive.compatibilityKinds
  const stateLabels = new Map<CompatibilityGroup['state'], I18nKey>([
    [copyKinds.active, K.CompatibilityActive],
    [copyKinds.retained, K.CompatibilityRetained],
    [copyKinds.staged, K.CompatibilityStaged],
  ])
  const checkStatus = $derived(
    check.phase === DeviceCheckPhase.Idle
      ? K.ReleaseCatalogNotChecked
      : check.phase === DeviceCheckPhase.Checking
        ? K.CompatibilityChecking
        : K.ReleaseCatalogUndetermined,
  )
  function copySummary(group: CompatibilityGroup): string {
    const request: CatalogTranslationRequest = {
      key: K.CompatibilityCopySummary,
      replacements: {
        format: t(group.format === copyKinds.baseline ? K.CompatibilityBaseline : K.CompatibilityIsolated),
        state: t(stateLabels.get(group.state) || K.CompatibilityUnconfirmed),
      },
    }
    return t(request)
  }
  function keyringVersion(group: CompatibilityGroup): string {
    const storage = group.keyringStorage
    if (storage.status === StorageObservationStatus.Observed)
      return storage.version
    if (storage.status === StorageObservationStatus.Absent)
      return t(K.ReleaseCatalogKeyringAbsent)
    if (storage.status === StorageObservationStatus.Unversioned)
      return t(K.ReleaseCatalogKeyringUnversioned)
    if (storage.status === StorageObservationStatus.Unsupported) {
      const request: CatalogTranslationRequest = {
        key: K.ReleaseCatalogUnsupportedEnvelope,
        replacements: { version: String(storage.envelopeVersion) },
      }
      return t(request)
    }
    return t(
      group.contents === copyKinds.keyring ||
        group.contents === copyKinds.vaultAndKeyring
        ? K.ReleaseCatalogKeyringUnreadable
        : K.ReleaseCatalogUndetermined,
    )
  }
</script>

<section
  aria-labelledby="local-storage-versions"
  class="mb-5 rounded-lg border border-border bg-card p-4"
>
  <div class="flex flex-wrap items-center justify-between gap-x-3 gap-y-1">
    <h2 id="local-storage-versions" class="text-lg font-semibold leading-tight">
      {t(K.ReleaseCatalogDeviceVersions)}
    </h2>
    <Button
      variant="plain"
      id="check-device-formats"
      data-testid="check-device-formats"
      aria-disabled={check.phase === DeviceCheckPhase.Checking}
      aria-describedby="local-check-description"
      onclick={oncheck}
      class="inline-flex min-h-11 items-center gap-2 rounded-md border border-border px-3 text-sm font-semibold hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring"
    >
      <RotateCw class="size-4 shrink-0" aria-hidden="true" />
      {t(
        check.phase === DeviceCheckPhase.Idle
          ? K.CompatibilityCheck
          : check.phase === DeviceCheckPhase.Checking
            ? K.CompatibilityChecking
            : K.CompatibilityRecheck,
      )}
    </Button>
  </div>
  <p id="local-check-description" class="mt-1 text-sm text-muted-foreground">
    {t(K.CompatibilityLocal)}
  </p>
  {#if check.phase === DeviceCheckPhase.Complete && check.report.groups.length > 1}
    <fieldset class="mt-3">
      <legend class="text-xs font-medium text-muted-foreground"
        >{t(K.CompatibilityChooseCopy)}</legend
      >
      <div class="mt-1 flex flex-wrap gap-1">
        {#each check.report.groups as item, index (item.format)}
          <Label
            variant="plain"
            class="inline-flex min-h-11 cursor-pointer items-center gap-2 border border-border px-2.5 text-sm has-checked:bg-secondary has-focus-visible:outline-2 has-focus-visible:outline-ring"
          >
            <input
              type="radio"
              name="local-generation"
              class="accent-primary"
              checked={index === check.selection}
              onchange={() => onselect(index)}
            />
            <span>{copySummary(item)}</span>
          </Label>
        {/each}
      </div>
    </fieldset>
  {/if}
  <dl class="observations mt-4">
    {#snippet schemas(
      vault: string,
      keyring: string,
      observedVault = false,
      observedKeyring = false,
    )}
      <div class="tile">
        <dt>
          <Vault class="size-4 shrink-0" aria-hidden="true" />{t(
            K.ReleaseCatalogVaultSchema,
          )}
        </dt>
        <dd class:observed={observedVault} data-testid="release-vault-schema">
          {vault}
        </dd>
      </div>
      <div class="tile">
        <dt>
          <KeyRound class="size-4 shrink-0" aria-hidden="true" />{t(
            K.ReleaseCatalogKeyringSchema,
          )}
        </dt>
        <dd
          class:observed={observedKeyring}
          data-testid="release-keyring-schema"
        >
          {keyring}
        </dd>
      </div>
    {/snippet}
    {#if check.phase === DeviceCheckPhase.Complete && selectedGroup}
      {@const group = selectedGroup}
      {#if check.report.groups.length === 1 && group.state !== copyKinds.active}
        <div class="col-span-full flex flex-wrap gap-x-2 text-sm">
          <dt>{t(K.CompatibilityChooseCopy)}</dt>
          <dd>
            {copySummary(group)}
          </dd>
        </div>
      {/if}
      {@render schemas(
        group.vaultStorage.status === StorageObservationStatus.Observed
          ? group.vaultStorage.version
          : t(
              group.vaultStorage.status === StorageObservationStatus.Absent
                ? K.ReleaseCatalogVaultAbsent
                : K.ReleaseCatalogUndetermined,
            ),
        keyringVersion(group),
        group.vaultStorage.status === StorageObservationStatus.Observed,
        group.keyringStorage.status === StorageObservationStatus.Observed,
      )}
    {:else if check.phase === DeviceCheckPhase.Complete && check.report.inventoryComplete}
      {@render schemas(
        t(K.ReleaseCatalogVaultAbsent),
        t(K.ReleaseCatalogKeyringAbsent),
      )}
    {:else}
      {@render schemas(t(checkStatus), t(checkStatus))}
    {/if}
  </dl>
  <ReleaseCompatibility {check} {onbrowse} {t} />
</section>

<style>
  .observations {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 0.375rem 0.5rem;
  }
  .tile {
    display: grid;
    grid-row: span 2;
    grid-template-rows: subgrid;
    align-items: start;
    padding: 0.75rem;
    border: 1px solid var(--border);
    border-radius: 0.375rem;
  }
  .tile dt {
    display: flex;
    align-items: baseline;
    gap: 0.375rem;
    font-size: 0.875rem;
    line-height: 1.25;
    color: var(--color-muted-foreground);
  }
  .tile dt :global(svg) {
    align-self: start;
  }
  .tile dd {
    font-size: 0.875rem;
    font-weight: 500;
    line-height: 1.35;
    overflow-wrap: anywhere;
  }
  .tile dd.observed {
    font-size: 1.375rem;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    line-height: 1.2;
  }
</style>

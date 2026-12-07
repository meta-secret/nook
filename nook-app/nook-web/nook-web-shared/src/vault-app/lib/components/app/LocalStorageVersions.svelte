<script lang="ts">
  import {
    DeviceCheckPhase,
    StorageObservationStatus,
    simpleReleaseArchive,
    type CompatibilityGroup,
    type DeviceCheck,
  } from '$lib/app/release-archive'
  import { I18N_KEYS as K, type I18nKey } from '../../../../generated/i18n-keys'

  let {
    check,
    oncheck,
    t,
  }: {
    check: DeviceCheck
    oncheck: () => void
    t: (key: I18nKey) => string
  } = $props()
  let checkButton: HTMLButtonElement
  export function focusCheckButton() {
    checkButton.focus()
  }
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
  function keyringVersion(group: CompatibilityGroup): string {
    const storage = group.keyringStorage
    switch (storage.status) {
      case StorageObservationStatus.Observed:
        return storage.version
      case StorageObservationStatus.Absent:
        return t(K.ReleaseCatalogKeyringAbsent)
      case StorageObservationStatus.Unversioned:
        return t(K.ReleaseCatalogKeyringUnversioned)
      case StorageObservationStatus.Unsupported:
        return (
          t(K.ReleaseCatalogUnknownStorageVersion) +
          ' · ' +
          t(K.ReleaseCatalogEnvelopeVersion) +
          ' ' +
          storage.envelopeVersion
        )
      case StorageObservationStatus.Unknown:
        return t(
          group.contents === copyKinds.keyring ||
            group.contents === copyKinds.vaultAndKeyring
            ? K.ReleaseCatalogKeyringUnreadable
            : K.ReleaseCatalogUndetermined,
        )
    }
  }
</script>

<section
  aria-labelledby="local-storage-versions"
  class="mb-5 border-y border-border bg-card px-4"
>
  <h2
    id="local-storage-versions"
    class="pt-4 text-lg font-semibold leading-tight"
  >
    {t(K.ReleaseCatalogDeviceVersions)}
  </h2>
  <dl class="mt-1 divide-y divide-border text-sm">
    {#snippet schemas(vault: string, keyring: string)}
      <div class="version-row">
        <dt>{t(K.ReleaseCatalogVaultSchema)}</dt>
        <dd data-testid="release-vault-schema">{vault}</dd>
      </div>
      <div class="version-row">
        <dt>{t(K.ReleaseCatalogKeyringSchema)}</dt>
        <dd data-testid="release-keyring-schema">{keyring}</dd>
      </div>
    {/snippet}
    {#if check.phase === DeviceCheckPhase.Complete && check.report.groups.length}
      {#each check.report.groups as group (group.format)}
        {#if check.report.groups.length > 1 || group.state !== copyKinds.active}
          <div class="version-row">
            <dt>{t(K.CompatibilityChooseCopy)}</dt>
            <dd>
              {t(
                group.format === copyKinds.baseline
                  ? K.CompatibilityBaseline
                  : K.CompatibilityIsolated,
              )} · {t(
                stateLabels.get(group.state) || K.CompatibilityUnconfirmed,
              )}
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
        )}
      {/each}
    {:else if check.phase === DeviceCheckPhase.Complete && check.report.inventoryComplete}
      {@render schemas(
        t(K.ReleaseCatalogVaultAbsent),
        t(K.ReleaseCatalogKeyringAbsent),
      )}
    {:else}
      {@render schemas(t(checkStatus), t(checkStatus))}
    {/if}
  </dl>
  <div
    class="flex flex-wrap items-center gap-x-3 gap-y-1 border-t border-border py-2"
  >
    <button
      type="button"
      bind:this={checkButton}
      data-testid="check-device-formats"
      disabled={check.phase === DeviceCheckPhase.Checking}
      onclick={oncheck}
      class="min-h-11 shrink-0 border border-border px-3 text-sm font-semibold hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring"
    >
      {t(
        check.phase === DeviceCheckPhase.Idle
          ? K.CompatibilityCheck
          : check.phase === DeviceCheckPhase.Checking
            ? K.CompatibilityChecking
            : K.CompatibilityRecheck,
      )}
    </button>
    <p class="min-w-36 flex-1 text-xs text-muted-foreground">
      {t(K.CompatibilityLocal)}
    </p>
  </div>
</section>

<style>
  .version-row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    align-items: baseline;
    gap: 0.75rem;
    padding-block: 0.65rem;
  }
  dt {
    color: var(--color-muted-foreground);
  }
  .version-row dd {
    font-weight: 600;
    overflow-wrap: anywhere;
    font-variant-numeric: tabular-nums;
  }
</style>

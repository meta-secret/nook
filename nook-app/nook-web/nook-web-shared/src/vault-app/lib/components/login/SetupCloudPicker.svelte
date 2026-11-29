<script lang="ts">
  import { Check, Database } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import {
    localizeProviderLabel,
    localizedProviderStorageDetail,
    type ProviderKind,
    type StorageProvider,
  } from '$lib/auth/providers'
  import ICloudMark from '$lib/components/provider-marks/ICloudMark.svelte'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    SETUP_CLOUD_SERVICES,
    SetupCloudBrand,
    SetupCloudService,
  } from './setup-cloud-service'
  import { onMount } from 'svelte'

  let {
    vault,
    mounts,
    selectedId,
    focusCurrent,
    onConnect,
    onKeep,
  }: {
    vault: VaultState
    mounts: StorageProvider[]
    selectedId: string
    focusCurrent: boolean
    onConnect: (kind: ProviderKind) => void
    onKeep: (mount: StorageProvider) => void
  } = $props()

  function details(mount: StorageProvider): string {
    const title: Parameters<typeof localizeProviderLabel>[0] = {
      label: mount.label,
      t: vault.t,
    }
    const detail: Parameters<typeof localizedProviderStorageDetail>[0] = {
      provider: mount,
      t: vault.t,
    }
    return [
      localizeProviderLabel(title),
      localizedProviderStorageDetail(detail),
    ]
      .filter(Boolean)
      .join(' · ')
  }

  let field: HTMLFieldSetElement
  onMount(() => {
    if (focusCurrent)
      field
        .querySelector<HTMLButtonElement>('button[aria-current="true"]')
        ?.focus()
  })
</script>

{#snippet mark(brand: SetupCloudBrand)}
  {#if brand === SetupCloudBrand.Drive}
    <svg width="29" height="29" viewBox="0 0 32 28" aria-hidden="true">
      <path fill="#34a853" d="M11 1h10L6 27 1 18z" />
      <path fill="#fbbc04" d="M11 1h10l10 17H21z" />
      <path fill="#4285f4" d="M11 18h20l-5 9H6z" />
    </svg>
  {:else if brand === SetupCloudBrand.ICloud}
    <ICloudMark class="size-8 text-sky-500" />
  {:else if brand === SetupCloudBrand.GitHub}
    <svg viewBox="0 0 24 24" width="29" height="29" aria-hidden="true">
      <path
        fill="currentColor"
        d="M12 .75C5.8.75.75 5.8.75 12c0 5 3.22 9.23 7.7 10.72.56.1.77-.24.77-.54l-.02-2.1c-3.13.68-3.79-1.33-3.79-1.33-.51-1.3-1.25-1.65-1.25-1.65-1.02-.7.08-.69.08-.69 1.13.08 1.72 1.16 1.72 1.16 1 1.72 2.63 1.22 3.27.93.1-.72.39-1.22.71-1.5-2.5-.29-5.13-1.25-5.13-5.56 0-1.23.44-2.23 1.16-3.02-.12-.29-.5-1.43.11-2.98 0 0 .95-.3 3.1 1.15.9-.25 1.86-.37 2.82-.38.95.01 1.91.13 2.8.38 2.16-1.46 3.1-1.15 3.1-1.15.62 1.55.24 2.69.12 2.98.72.79 1.16 1.79 1.16 3.02 0 4.32-2.63 5.27-5.15 5.55.4.35.76 1.04.76 2.1v3.09c0 .3.2.65.78.54A11.25 11.25 0 0 0 23.25 12C23.25 5.8 18.2.75 12 .75Z"
      />
    </svg>
  {:else}
    <Database size={29} strokeWidth={1.6} aria-hidden="true" />
  {/if}
{/snippet}

<fieldset bind:this={field} class="min-w-0" data-testid="provider-picker-list">
  <legend class="sr-only">{vault.t(I18N_KEYS.FirstRunGuideChooseCloud)}</legend>
  <div class="services">
    {#each SETUP_CLOUD_SERVICES as service (service.brand)}
      {@const brandLabel = vault.t(
        service.brand === SetupCloudBrand.S3
          ? I18N_KEYS.FirstRunGuideS3Brand
          : service.label,
      )}
      {@const serviceView = new SetupCloudService(service.kind)}
      {@const sameService = mounts.filter((mount) =>
        serviceView.matches(mount),
      )}
      {#if serviceView.supports(vault.vaultArchitecture.replication_type)}
        {#each sameService as mount (mount.id)}
          {@const current = selectedId === mount.id}
          {@const actionLabel: Parameters<typeof vault.t>[0] = {
            key: current
              ? I18N_KEYS.FirstRunGuideKeepCloud
              : I18N_KEYS.FirstRunGuideChooseOtherCloud,
            replacements: {
              cloud:
                sameService.length > 1
                  ? details(mount)
                  : vault.t(service.label),
            },
          }}
          <button
            type="button"
            data-testid={service.testId}
            aria-label={vault.t(actionLabel)}
            {...current ? { 'aria-current': 'true' } : {}}
            onclick={() => onKeep(mount)}
          >
            <span class="mark"
              >{@render mark(service.brand)}{#if current}<span class="checked"
                  ><Check size={12} aria-hidden="true" /></span
                >{/if}</span
            >
            <span>{brandLabel}</span>
            {#if sameService.length > 1}
              <small>{details(mount)}</small>
            {/if}
          </button>
        {:else}
          <button
            type="button"
            data-testid={service.testId}
            aria-label={vault.t(service.label)}
            onclick={() => onConnect(service.kind)}
          >
            <span class="mark">{@render mark(service.brand)}</span>
            <span>{brandLabel}</span>
          </button>
        {/each}
      {/if}
    {/each}
  </div>
</fieldset>

<style>
  .services {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 0.5rem;
  }
  button {
    display: grid;
    justify-items: center;
    align-content: start;
    gap: 0.42rem;
    min-width: 3.7rem;
    max-width: 6.7rem;
    padding: 0.25rem;
    font-size: 0.78rem;
    font-weight: 550;
    line-height: 1.15;
    cursor: pointer;
  }
  small {
    overflow-wrap: anywhere;
    color: var(--setup-quiet);
  }
  .mark {
    display: grid;
    place-items: center;
    position: relative;
    width: 3.25rem;
    height: 3.25rem;
    border: 1px solid var(--setup-rule);
    background: var(--setup-canvas);
  }
  button:hover .mark,
  button[aria-current] .mark {
    border-color: var(--setup-quiet);
    background: var(--setup-action);
  }
  button:focus-visible {
    outline: 0;
  }
  button:focus-visible .mark {
    outline: 1px dashed var(--setup-ink);
    outline-offset: 3px;
  }
  .checked {
    position: absolute;
    right: -0.3rem;
    bottom: -0.24rem;
    display: grid;
    place-items: center;
    width: 1.1rem;
    height: 1.1rem;
    border-radius: 50%;
    background: var(--setup-signal);
    color: var(--setup-canvas);
  }
  @media (max-width: 540px) {
    .services {
      display: grid;
      grid-template-columns: repeat(4, minmax(0, 1fr));
      gap: 0.4rem;
    }
    button {
      min-width: 0;
      padding-inline: 0;
      overflow-wrap: anywhere;
    }
    .mark {
      width: min(3.25rem, 100%);
    }
  }
</style>

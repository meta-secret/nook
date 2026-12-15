<script lang="ts">
  import { ChevronDown } from '@lucide/svelte'
  import { Button } from '$lib/components/ui/button'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import SetupCloudMark from './SetupCloudMark.svelte'
  import VaultPictogram from './VaultPictogram.svelte'
  import { PictogramKind } from './pictogram-kind'
  import { SetupCloudBrand } from './setup-cloud-service'

  let {
    vault,
    brand,
    expanded,
    controls,
    toggle,
  }: {
    vault: VaultState
    brand: SetupCloudBrand | false
    expanded: boolean
    controls: string
    toggle: () => void
  } = $props()

  const labels = {
    [SetupCloudBrand.Drive]: I18N_KEYS.ProviderPickerGoogleDrive,
    [SetupCloudBrand.S3]: I18N_KEYS.FirstRunGuideS3Brand,
    [SetupCloudBrand.GitHub]: I18N_KEYS.ProviderPickerGithub,
    [SetupCloudBrand.ICloud]: I18N_KEYS.ProviderPickerIcloud,
  }
  const caption = $derived.by(() => {
    switch (brand) {
      case false:
        return vault.t(I18N_KEYS.FirstRunGuideMyOwnCloud)
      case SetupCloudBrand.Drive:
      case SetupCloudBrand.GitHub:
      case SetupCloudBrand.ICloud:
      case SetupCloudBrand.S3: {
        const request: Parameters<typeof vault.t>[0] = {
          key: I18N_KEYS.FirstRunGuideCloudConnected,
          replacements: { cloud: vault.t(labels[brand]) },
        }
        return vault.t(request)
      }
    }
  })
  const accessibleName = $derived(
    [caption, !brand && vault.t(I18N_KEYS.FirstRunGuideCloudExamples)]
      .filter(Boolean)
      .join(' '),
  )
</script>

<Button
  variant="plain"
  class="location cloud cloud-trigger"
  aria-label={accessibleName}
  aria-controls={controls}
  aria-expanded={expanded}
  onclick={toggle}
>
  <span class="art" aria-hidden="true">
    <VaultPictogram kind={PictogramKind.Cloud} />
    <span class="marks">
      {#if brand}
        <SetupCloudMark {brand} />
      {:else}
        <SetupCloudMark brand={SetupCloudBrand.Drive} />
        <span class="divider"></span>
        <SetupCloudMark brand={SetupCloudBrand.S3} />
      {/if}
    </span>
  </span>
  <span class="location-label">
    {caption}
    <ChevronDown aria-hidden="true" size={14} />
  </span>
</Button>

<style>
  :global(button.cloud-trigger) {
    grid-row: 1 / span 2;
    grid-column: 2;
    display: grid;
    grid-template-rows: subgrid;
    grid-template-columns: minmax(0, 1fr);
    min-width: 0;
    min-height: 44px;
    justify-items: center;
    color: var(--setup-quiet);
    text-align: center;
    cursor: pointer;
  }
  :global(button.cloud-trigger:focus-visible) {
    outline: 2px solid var(--ring);
    outline-offset: 3px;
  }
  .location-label {
    position: relative;
    box-sizing: border-box;
    padding-inline: 1rem;
  }
  .location-label :global(svg) {
    position: absolute;
    inset-inline-end: 0;
    top: 50%;
    translate: 0 -50%;
  }
  :global(.cloud-trigger[aria-expanded='true']) .location-label :global(svg) {
    rotate: 180deg;
  }
  @media (prefers-reduced-motion: no-preference) {
    .location-label :global(svg) {
      transition: rotate 160ms ease;
    }
  }
  .art {
    position: relative;
    align-self: center;
    width: var(--cloud-size);
    display: grid;
    color: light-dark(var(--foreground), var(--primary));
    transition:
      transform 180ms ease,
      opacity 280ms ease;
  }
  .art > :global(svg) {
    width: 100%;
    height: auto;
  }
  .marks {
    position: absolute;
    inset: 47% 0 13%;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--dot-pitch);
  }
  .marks :global(svg) {
    width: 19%;
    height: auto;
  }
  .marks :global(svg:only-child) {
    width: 22%;
  }
  .divider {
    height: 65%;
    border-inline-start: 1px dotted currentColor;
  }
  :global(.cloud-trigger:is(:hover, :focus-visible, [aria-expanded='true']))
    .art {
    transform: scale(1.06);
  }
  :global(.cloud-trigger:is(:hover, :focus-visible, [aria-expanded='true']))
    .marks
    :global(.lucide-database) {
    color: var(--setup-emphasis, #fc6701);
  }
  :global(.locations.offline) .art {
    opacity: 0;
  }
  @media (prefers-reduced-motion: reduce) {
    .art {
      transition: none;
    }
  }
</style>

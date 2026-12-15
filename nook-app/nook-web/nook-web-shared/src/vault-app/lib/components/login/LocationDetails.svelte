<script lang="ts">
  import { Cloud, LockKeyhole, MonitorSmartphone, X } from '@lucide/svelte'
  import { Button } from '$lib/components/ui/button'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import SetupCloudMark from './SetupCloudMark.svelte'
  import { SetupCloudBrand } from './setup-cloud-service'
  import { SetupDetail } from './setup-detail'

  let {
    vault,
    detail,
    panelId,
    onClose,
  }: {
    vault: VaultState
    detail: SetupDetail
    panelId: string
    onClose: () => void
  } = $props()

  const content = $derived.by(() => {
    switch (detail) {
      case SetupDetail.Device:
        return {
          icon: LockKeyhole,
          title: I18N_KEYS.FirstRunGuideDetailDevice,
          body: I18N_KEYS.FirstRunGuideDetailDeviceBody,
        }
      case SetupDetail.Cloud:
        return {
          icon: Cloud,
          title: I18N_KEYS.FirstRunGuideDetailCloud,
          body: I18N_KEYS.FirstRunGuideDetailCloudBody,
        }
      case SetupDetail.Others:
        return {
          icon: MonitorSmartphone,
          title: I18N_KEYS.FirstRunGuideDetailOthers,
          body: I18N_KEYS.FirstRunGuideDetailOthersBody,
        }
      case SetupDetail.Closed:
      case SetupDetail.Help:
      case SetupDetail.HelpOffline:
        return false
    }
  })
</script>

<section id={panelId} hidden={!content} aria-labelledby="{panelId}-title">
  {#if content}
    <h2 id="{panelId}-title">
      <content.icon size={20} aria-hidden="true" />
      {vault.t(content.title)}
    </h2>
    <Button
      variant="plain"
      class="close-details"
      aria-label={vault.t(I18N_KEYS.FirstRunGuideDetailClose)}
      onclick={onClose}
    >
      <X size={18} aria-hidden="true" />
    </Button>
    <p>
      {vault.t(content.body)}
      {#if detail === SetupDetail.Cloud}
        <span class="provider"
          ><SetupCloudMark brand={SetupCloudBrand.Drive} />{vault.t(
            I18N_KEYS.ProviderPickerGoogleDrive,
          )}</span
        >
        {vault.t(I18N_KEYS.FirstRunOr)}
        <span class="provider"
          ><SetupCloudMark brand={SetupCloudBrand.S3} />{vault.t(
            I18N_KEYS.FirstRunGuideDetailS3,
          )}</span
        >.
      {/if}
    </p>
  {/if}
</section>

<style>
  section:not([hidden]) {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 44px;
    align-items: center;
    padding: 6px 6px 18px 18px;
    margin-bottom: 1.75rem;
    background: color-mix(in srgb, var(--setup-ink) 5%, transparent);
    color: var(--setup-ink);
    text-align: start;
    font-size: 1rem;
    line-height: 1.5;
  }
  h2 {
    display: flex;
    align-items: center;
    gap: 10px;
    font-weight: 600;
    font-size: inherit;
    overflow-wrap: anywhere;
  }
  h2 :global(svg) {
    flex: none;
  }
  section :global(.close-details) {
    display: grid;
    place-items: center;
    width: 44px;
    height: 44px;
    cursor: pointer;
    color: var(--setup-quiet);
  }
  section :global(.close-details:hover) {
    color: var(--setup-ink);
  }
  section :global(.close-details:focus-visible) {
    outline: 2px solid var(--ring);
  }
  p {
    grid-column: 1 / -1;
    margin-inline: 30px 12px;
    text-wrap: pretty;
    overflow-wrap: anywhere;
  }
  .provider {
    display: inline-flex;
    gap: 4px;
    align-items: center;
    vertical-align: bottom;
  }
  .provider :global(svg) {
    width: 16px;
    height: 16px;
  }
  @media (max-width: 30rem) {
    section:not([hidden]) {
      padding: 4px 4px 12px 12px;
    }
    p {
      margin-inline: 0 8px;
    }
  }
</style>

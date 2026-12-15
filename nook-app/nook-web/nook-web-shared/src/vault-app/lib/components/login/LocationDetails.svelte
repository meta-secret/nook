<script lang="ts">
  import { Cloud, LockKeyholeOpen, MonitorSmartphone, X } from '@lucide/svelte'
  import { Button } from '$lib/components/ui/button'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import SyncIllustration from './SyncIllustration.svelte'
  import DeviceIllustration from './DeviceIllustration.svelte'
  import { SetupDetail, type SyncExample } from './setup-detail'

  let {
    vault,
    detail,
    panelId,
    example,
    onExample,
    onClose,
  }: {
    vault: VaultState
    detail: SetupDetail
    panelId: string
    example: SyncExample | false
    onExample: (choice: SyncExample) => void
    onClose: () => void
  } = $props()

  const content = $derived.by(() => {
    switch (detail) {
      case SetupDetail.Device:
        return {
          icon: LockKeyholeOpen,
          title: I18N_KEYS.FirstRunGuideDetailDevice,
        }
      case SetupDetail.Cloud:
        return {
          icon: Cloud,
          title: I18N_KEYS.FirstRunGuideDetailCloud,
        }
      case SetupDetail.Others:
        return {
          icon: MonitorSmartphone,
          title: I18N_KEYS.FirstRunGuideDetailOthers,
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
    <div class="illustration">
      {#if detail === SetupDetail.Cloud}
        <SyncIllustration {vault} {example} {onExample} />
      {:else if detail === SetupDetail.Device || detail === SetupDetail.Others}
        <DeviceIllustration {vault} {detail} />
      {/if}
    </div>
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
  .illustration {
    grid-column: 1 / -1;
    min-width: 0;
    margin-block-start: 0.75rem;
    margin-inline-end: 12px;
    font-size: 1rem;
  }
  @media (max-width: 30rem) {
    section:not([hidden]) {
      padding: 4px 4px 12px 12px;
    }
    .illustration {
      margin-inline-end: 8px;
    }
  }
</style>

<script lang="ts">
  import BrowserDataCleanup from './settings/BrowserDataCleanup.svelte'
  import { ChevronRight, Tag } from '@lucide/svelte'
  import { buttonVariants } from '$lib/components/ui/button'
  import { simpleReleaseArchive } from '$lib/app/release-archive'
  import type { VaultState } from '$lib/vault.svelte'
  import { I18N_KEYS } from '../../../generated/i18n-keys'

  let { vault, onOpen, active = false }: {
    vault: VaultState
    onOpen?: () => void
    active?: boolean
  } = $props()

  let expanded = $state(false)
  const actionOptions: Parameters<typeof buttonVariants>[0] = {
    variant: 'ghost',
    size: 'sm',
    class: 'h-auto min-h-11 max-w-full gap-2 px-2 text-start whitespace-normal text-muted-foreground hover:text-foreground aria-[current=page]:bg-accent aria-[current=page]:text-foreground',
  }
  const actionStyle = buttonVariants(actionOptions)

  function open(event: MouseEvent) {
    if (!onOpen) return simpleReleaseArchive.open(event)
    if (event.button || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return
    event.preventDefault()
    onOpen()
  }
  const version = simpleReleaseArchive.supported
    ? simpleReleaseArchive.displayVersion(simpleReleaseArchive.model().build)
    : ''
</script>

<details bind:open={expanded} class="group min-w-0">
  <summary
    class="inline-flex min-h-11 w-fit cursor-pointer list-none items-center gap-2 px-2 text-sm font-medium text-muted-foreground hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring [&::-webkit-details-marker]:hidden"
    data-testid="keyring-more-options"
  >
    <ChevronRight aria-hidden="true" class="size-4 shrink-0 group-open:rotate-90" />
    {vault.t(I18N_KEYS.SettingsMoreOptions)}
  </summary>
  <div class="grid min-w-0 justify-items-start ps-5">
    {#if simpleReleaseArchive.supported}
      <nav class="min-w-0 max-w-full" aria-label={vault.t(I18N_KEYS.WorkspaceNavLabel)}>
        <a
          class={actionStyle}
          href={simpleReleaseArchive.localizedHref(vault.locale)}
          onclick={open}
          aria-current={active ? 'page' : 'false'}
          data-testid="dashboard-nook-versions"
        >
          <Tag class="size-4 shrink-0" aria-hidden="true" />
          <span class="[overflow-wrap:anywhere]">
            {vault.t(I18N_KEYS.ReleaseCatalogVersions)}
            <span aria-hidden="true">·</span>
            {version ? 'v' + version : vault.t(I18N_KEYS.ReleaseCatalogVersionUnavailable)}
          </span>
        </a>
      </nav>
    {/if}
    {#if expanded}<BrowserDataCleanup {vault} picker />{/if}
  </div>
</details>

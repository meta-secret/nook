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

  const actionStyle = buttonVariants({
    variant: 'ghost',
    size: 'sm',
    class: 'h-auto min-h-11 max-w-full gap-2 px-2 text-muted-foreground hover:text-foreground aria-[current=page]:bg-accent aria-[current=page]:text-foreground',
  })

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

<div class="grid min-w-0 grid-cols-[minmax(0,max-content)_minmax(0,max-content)] items-center gap-x-3 gap-y-2">
  {#if simpleReleaseArchive.supported}
    <nav class="min-w-0" aria-label={vault.t(I18N_KEYS.WorkspaceNavLabel)}>
      <a
        class={actionStyle}
        href={simpleReleaseArchive.localizedHref(vault.locale)}
        onclick={open}
        aria-current={active ? 'page' : 'false'}
        data-testid="dashboard-nook-versions"
      >
        <Tag class="size-4 shrink-0" aria-hidden="true" />
        <span class="flex min-w-0 flex-wrap items-baseline gap-x-2 text-start whitespace-normal [overflow-wrap:anywhere]">
          <span>{vault.t(I18N_KEYS.ReleaseCatalogVersions)}</span>
          <span class="font-mono text-xs tabular-nums text-muted-foreground">
            {version ? 'v' + version : vault.t(I18N_KEYS.ReleaseCatalogVersionUnavailable)}
          </span>
        </span>
        <ChevronRight class="size-4 shrink-0" aria-hidden="true" />
      </a>
    </nav>
  {/if}
  <BrowserDataCleanup {vault} picker />
</div>

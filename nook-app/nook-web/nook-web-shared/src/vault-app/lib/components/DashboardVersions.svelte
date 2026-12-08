<script lang="ts">
  import { ChevronRight, Tag } from '@lucide/svelte'
  import { simpleReleaseArchive } from '$lib/app/release-archive'
  import type { VaultState } from '$lib/vault.svelte'
  import { I18N_KEYS } from '../../../generated/i18n-keys'

  let { vault, onOpen, active = false }: {
    vault: VaultState
    onOpen?: () => void
    active?: boolean
  } = $props()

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

{#if simpleReleaseArchive.supported}
  <nav class="mt-3 w-full" aria-label={vault.t(I18N_KEYS.WorkspaceNavLabel)}>
    <a
      class="flex min-h-11 w-full items-center gap-2 rounded-sm px-3 text-sm font-medium text-muted-foreground hover:bg-accent hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring"
      href={simpleReleaseArchive.localizedHref(vault.locale)}
      onclick={open}
      aria-current={active ? 'page' : undefined}
      data-testid="dashboard-nook-versions"
    >
      <Tag class="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
      {vault.t(I18N_KEYS.ReleaseCatalogVersions)}
      <span class="ml-auto tabular-nums text-muted-foreground">
        {version ? 'v' + version : vault.t(I18N_KEYS.ReleaseCatalogVersionUnavailable)}
      </span>
      <ChevronRight class="size-4 shrink-0" aria-hidden="true" />
    </a>
  </nav>
{/if}

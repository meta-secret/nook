<script lang="ts">
  import { ChevronRight, Tag } from '@lucide/svelte'
  import { buttonVariants } from '$lib/components/ui/button'
  import { simpleReleaseArchive } from '$lib/app/release-archive'
  import type { VaultState } from '$lib/vault.svelte'
  import { I18N_KEYS } from '../../../generated/i18n-keys'

  let { vault, onOpen, active = false, compact = false }: {
    vault: VaultState
    onOpen?: () => void
    active?: boolean
    compact?: boolean
  } = $props()

  const actionOptions: Parameters<typeof buttonVariants>[0] = $derived({
    variant: 'ghost',
    size: 'sm',
    class: compact
      ? 'min-h-11 max-w-full gap-2 px-2 text-muted-foreground hover:text-foreground'
      : 'min-h-11 w-full justify-start rounded-none border border-border bg-background text-foreground active:bg-muted aria-[current=page]:border-muted-foreground aria-[current=page]:bg-accent focus-visible:ring-inset focus-visible:ring-offset-0',
  })
  const actionStyle = $derived(buttonVariants(actionOptions))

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
      class={actionStyle}
      href={simpleReleaseArchive.localizedHref(vault.locale)}
      onclick={open}
      aria-current={active ? 'page' : undefined}
      data-testid="dashboard-nook-versions"
    >
      <Tag class="size-4 shrink-0" aria-hidden="true" />
      {vault.t(I18N_KEYS.ReleaseCatalogVersions)}
      <span class="ml-auto font-mono text-xs tabular-nums text-muted-foreground">
        {version ? 'v' + version : vault.t(I18N_KEYS.ReleaseCatalogVersionUnavailable)}
      </span>
      <ChevronRight class="size-4 shrink-0" aria-hidden="true" />
    </a>
  </nav>
{/if}

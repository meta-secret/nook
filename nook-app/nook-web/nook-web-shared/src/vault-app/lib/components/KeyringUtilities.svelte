<script lang="ts">
  import BrowserDataCleanup from './settings/BrowserDataCleanup.svelte'
  import { Ellipsis, Tag } from '@lucide/svelte'
  import { buttonVariants } from '$lib/components/ui/button'
  import { simpleReleaseArchive } from '$lib/app/release-archive'
  import type { VaultState } from '$lib/vault.svelte'
  import { I18N_KEYS } from '../../../generated/i18n-keys'
  import { KeyringUtilitiesLayout } from './keyring-utilities-layout'

  let { vault, layout, onOpen, active = false }: {
    vault: VaultState
    layout: KeyringUtilitiesLayout
    onOpen?: () => void
    active?: boolean
  } = $props()

  const panelId = $props.id()
  const bar = $derived(layout === KeyringUtilitiesLayout.ActionBar)
  let expanded = $state(false)
  let root: HTMLDivElement
  let trigger: HTMLButtonElement
  const actionOptions: Parameters<typeof buttonVariants>[0] = {
    variant: 'ghost',
    size: 'sm',
    class: 'h-auto min-h-11 w-full justify-start gap-2.5 rounded-md px-2.5 py-2 text-start whitespace-normal text-popover-foreground aria-[current=page]:bg-accent aria-[current=page]:text-foreground',
  }
  const actionStyle = buttonVariants(actionOptions)

  function open(event: MouseEvent) {
    if (event.button || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return
    expanded = false
    if (!onOpen) return simpleReleaseArchive.open(event)
    event.preventDefault()
    onOpen()
  }

  function closeOnEscape(event: KeyboardEvent) {
    if (!expanded || event.key !== 'Escape') return
    event.preventDefault()
    event.stopPropagation()
    expanded = false
    trigger.focus()
  }

  function closeOutside(event: PointerEvent | FocusEvent) {
    if (expanded && event.target instanceof Node && !root.contains(event.target)) {
      expanded = false
    }
  }
  const version = simpleReleaseArchive.supported
    ? simpleReleaseArchive.displayVersion(simpleReleaseArchive.model().build)
    : ''
</script>

<svelte:document onkeydown={closeOnEscape} onpointerdown={closeOutside} onfocusin={closeOutside} />

<div
  bind:this={root}
  class={bar ? 'contents' : ['relative min-w-0', expanded && 'z-40']}
>
  <button
    type="button"
    bind:this={trigger}
    class={[
      'flex cursor-pointer items-center justify-center text-foreground hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring',
      bar
        ? 'min-h-11 w-11 self-stretch text-muted-foreground hover:text-foreground focus-visible:-outline-offset-2 aria-expanded:bg-accent aria-expanded:text-foreground'
        : 'ms-auto size-11 rounded-md border border-border',
    ]}
    aria-label={vault.t(I18N_KEYS.SettingsMoreOptions)}
    aria-expanded={expanded}
    aria-controls={panelId}
    title={vault.t(I18N_KEYS.SettingsMoreOptions)}
    data-testid="keyring-more-options"
    onclick={() => (expanded = !expanded)}
  >
    <Ellipsis class="size-5" aria-hidden="true" />
  </button>
  <div
    id={panelId}
    hidden={!expanded}
    class={[
      'grid max-h-[65dvh] grid-cols-1 divide-y divide-border overflow-y-auto bg-popover px-2 py-1 text-popover-foreground',
      bar
        ? 'col-span-full border-t border-border'
        : 'options-popover absolute end-0 top-full z-50 mt-1.5 w-72 max-w-[var(--keyring-popover-max-width,100%)] rounded-md border border-border shadow-lg',
    ]}
    data-testid="keyring-options-popover"
  >
    {#if simpleReleaseArchive.supported}
      <nav class="min-w-0 py-0.5" aria-label={vault.t(I18N_KEYS.WorkspaceNavLabel)}>
        <a
          class={actionStyle}
          href={simpleReleaseArchive.localizedHref(vault.locale)}
          onclick={open}
          aria-current={active ? 'page' : 'false'}
          data-testid="dashboard-nook-versions"
        >
          <Tag class="size-4 shrink-0" aria-hidden="true" />
          <span class="whitespace-nowrap">{vault.t(I18N_KEYS.ReleaseCatalogVersions)}</span>
          <span class="ms-auto text-end text-sm text-muted-foreground [overflow-wrap:anywhere]" data-testid="keyring-options-version">
            {version ? 'v' + version : vault.t(I18N_KEYS.ReleaseCatalogVersionUnavailable)}
          </span>
        </a>
      </nav>
    {/if}
    {#if expanded}
      <div class="min-w-0 py-0.5"><BrowserDataCleanup {vault} picker /></div>
    {/if}
  </div>
</div>

<style>
  /* The card silhouette clips overlays. Expand its switcher so the confirmation
     and both actions stay inside the frame. */
  :global(.nk-identity-card-frame) .options-popover {
    position: static;
    margin-inline-start: auto;
  }
</style>

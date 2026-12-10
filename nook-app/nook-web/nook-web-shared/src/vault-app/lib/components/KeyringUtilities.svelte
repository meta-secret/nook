<script lang="ts">
  import BrowserDataCleanup from './settings/BrowserDataCleanup.svelte'
  import { Ellipsis, ScrollText, Tag } from '@lucide/svelte'
  import { LOGS_PATH } from '$lib/content/legal'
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

  let expanded = $state(false)
  let root = $state<HTMLDetailsElement>()
  let trigger = $state<HTMLElement>()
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
    trigger?.focus()
  }

  function closeOutside(event: PointerEvent | FocusEvent) {
    if (expanded && event.target instanceof Node && !root?.contains(event.target)) {
      expanded = false
    }
  }
  const version = simpleReleaseArchive.supported
    ? simpleReleaseArchive.displayVersion(simpleReleaseArchive.model().build)
    : ''
</script>

<svelte:document onkeydown={closeOnEscape} onpointerdown={closeOutside} onfocusin={closeOutside} />

{#snippet versions()}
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
{/snippet}

{#snippet logs()}
  <!-- A diagnostic aid: a footnote under versions and data clearing, which
       lead. A new tab keeps this vault open. -->
  <a
    class="logs-link"
    href={LOGS_PATH}
    target="_blank"
    rel="noopener"
    data-testid="keyring-app-logs"
  >
    <ScrollText class="size-3.5 shrink-0" aria-hidden="true" />
    {vault.t(I18N_KEYS.SettingsAppLogs)}
  </a>
{/snippet}

{#if layout === KeyringUtilitiesLayout.Inline}
  <div class="min-w-0">
    <div class="utility-cells" data-testid="keyring-utilities">
      {@render versions()}
      <div class="min-w-0"><BrowserDataCleanup {vault} picker /></div>
    </div>
    {@render logs()}
  </div>
{:else}
<details bind:this={root} bind:open={expanded} class="relative min-w-0 open:z-40">
  <summary
    bind:this={trigger}
    class="ms-auto flex size-11 cursor-pointer list-none items-center justify-center rounded-md border border-border text-foreground hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring [&::-webkit-details-marker]:hidden"
    aria-label={vault.t(I18N_KEYS.SettingsMoreOptions)}
    title={vault.t(I18N_KEYS.SettingsMoreOptions)}
    data-testid="keyring-more-options"
  >
    <Ellipsis class="size-5" aria-hidden="true" />
  </summary>
  <div
    class="options-popover absolute end-0 top-full z-50 mt-1.5 grid max-h-[65dvh] w-72 max-w-[var(--keyring-popover-max-width,100%)] grid-cols-1 divide-y divide-border overflow-y-auto rounded-md border border-border bg-popover px-2 py-1 text-popover-foreground shadow-lg"
    data-testid="keyring-options-popover"
  >
    {@render versions()}
    {#if expanded}
      <div class="min-w-0 py-0.5"><BrowserDataCleanup {vault} picker /></div>
    {/if}
    <div class="py-0.5">{@render logs()}</div>
  </div>
</details>
{/if}

<style>
  /* A second row of cells joined under the keyring card's action bar. */
  .utility-cells {
    display: grid;
    grid-auto-columns: minmax(0, 1fr);
    grid-auto-flow: column;
    min-width: 0;
    margin-top: -1px;
    border: 1px solid var(--border);
    background: var(--background);
  }
  .utility-cells > :global(* + *) {
    border-inline-start: 1px solid var(--border);
  }
  .utility-cells :global(:is(a, button)) {
    min-height: 2.75rem;
    height: 100%;
    border-radius: 0;
    padding-inline: 0.875rem;
    font-size: 0.8125rem;
  }
  .utility-cells :global(:is(a, button):focus-visible) {
    outline-offset: -2px;
  }
  .utility-cells :global([data-testid='keyring-options-version']) {
    font: 0.75rem var(--font-mono);
  }
  @container (max-width: 28rem) {
    .utility-cells {
      grid-auto-flow: row;
    }
    .utility-cells > :global(* + *) {
      border-inline-start: 0;
      border-top: 1px solid var(--border);
    }
  }
  .logs-link {
    display: inline-flex;
    align-items: center;
    gap: 0.375rem;
    min-height: 2rem;
    padding: 0.25rem 0.875rem;
    font-size: 0.75rem;
    color: var(--muted-foreground);
  }
  .logs-link:hover {
    color: var(--foreground);
    text-decoration: underline;
    text-underline-offset: 0.2em;
  }
  .logs-link:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: -2px;
  }
  /* The card silhouette clips overlays. Expand its switcher so the confirmation
     and both actions stay inside the frame. */
  :global(.nk-identity-card-frame) .options-popover {
    position: static;
    margin-inline-start: auto;
  }
</style>

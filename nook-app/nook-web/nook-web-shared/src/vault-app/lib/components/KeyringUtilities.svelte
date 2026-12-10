<script lang="ts">
  import BrowserDataCleanup from './settings/BrowserDataCleanup.svelte'
  import { Ellipsis, ExternalLink, ScrollText, Tag } from '@lucide/svelte'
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
  const versionLabel = $derived(
    version
      ? 'v' + version
    : vault.t(I18N_KEYS.ReleaseCatalogVersionUnavailable),
  )
</script>

<svelte:document onkeydown={closeOnEscape} onpointerdown={closeOutside} onfocusin={closeOutside} />

{#snippet versions()}
  {#if simpleReleaseArchive.supported}
    <nav class="versions-cell" aria-label={vault.t(I18N_KEYS.WorkspaceNavLabel)}>
      <a
        class={actionStyle}
        href={simpleReleaseArchive.localizedHref(vault.locale)}
        onclick={open}
        aria-current={active ? 'page' : 'false'}
        data-testid="dashboard-nook-versions"
      >
        <Tag class="size-4 shrink-0" aria-hidden="true" />
        <span class="whitespace-nowrap">{vault.t(I18N_KEYS.ReleaseCatalogVersions)}</span>
        <span class="ms-auto min-w-0 truncate text-end text-muted-foreground" title={versionLabel} data-testid="keyring-options-version">
          {versionLabel}
        </span>
      </a>
    </nav>
  {/if}
{/snippet}

{#snippet logs()}
  <!-- A diagnostic aid beside versions, quieter than both it and data
       clearing. A new tab keeps this vault open. -->
  <a
    class="logs-cell"
    href={LOGS_PATH}
    target="_blank"
    rel="noopener"
    data-testid="keyring-app-logs"
  >
    <ScrollText class="size-3.5 shrink-0" aria-hidden="true" />
    <span class="truncate">{vault.t(I18N_KEYS.SettingsAppLogs)}</span>
    <ExternalLink class="ms-auto size-3 shrink-0" aria-hidden="true" />
  </a>
{/snippet}

{#snippet cells()}
  <div class="utility-row" data-testid="keyring-utilities">
    {@render versions()}
    {@render logs()}
  </div>
{/snippet}

{#snippet cleanup()}
  <!-- Clearing this browser stands apart, last, in its own red-edged box. -->
  <div class="danger-box" data-testid="keyring-data-cleanup">
    <BrowserDataCleanup {vault} picker />
  </div>
{/snippet}

{#if layout === KeyringUtilitiesLayout.Inline}
  <div class="min-w-0 inline-utilities">
    {@render cells()}
    {@render cleanup()}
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
    class="options-popover absolute end-0 top-full z-50 mt-1.5 grid max-h-[65dvh] w-80 max-w-[var(--keyring-popover-max-width,100%)] grid-cols-1 overflow-y-auto rounded-md border border-border bg-popover p-2 text-popover-foreground shadow-lg"
    data-testid="keyring-options-popover"
  >
    {@render cells()}
    {#if expanded}
      {@render cleanup()}
    {/if}
  </div>
</details>
{/if}

<style>
  /* Versions and logs: one row of two cells, versions leading and logs
     as small as its label. Inline, the row joins under the keyring card's action bar. */
  .utility-row {
    display: flex;
    min-width: 0;
    border: 1px solid var(--border);
    background: var(--background);
  }
  .inline-utilities > .utility-row {
    margin-top: -1px;
  }
  .versions-cell {
    flex: 2 1 0;
    min-width: 0;
  }
  .utility-row :global(:is(a, button)) {
    min-height: 2.75rem;
    height: 100%;
    border-radius: 0;
    padding-inline: 0.875rem;
    font-size: 0.8125rem;
  }
  .utility-row :global(:is(a, button):focus-visible) {
    outline-offset: -2px;
  }
  .utility-row :global([data-testid='keyring-options-version']) {
    font: 0.75rem var(--font-mono);
  }
  .utility-row .logs-cell {
    display: flex;
    flex: 0 0 auto;
    min-width: 6.5rem;
    align-items: center;
    gap: 0.375rem;
    font-size: 0.75rem;
    color: var(--muted-foreground);
  }
  .versions-cell + .logs-cell {
    border-inline-start: 1px solid var(--border);
  }
  .logs-cell:hover {
    background: var(--accent);
    color: var(--foreground);
  }
  .danger-box {
    margin-top: 0.625rem;
    border: 1px solid color-mix(in srgb, var(--destructive) 45%, var(--border));
    background: color-mix(in srgb, var(--destructive) 6%, var(--background));
  }
  .danger-box :global(button) {
    min-height: 2.75rem;
    border-radius: 0;
    padding-inline: 0.875rem;
    font-size: 0.8125rem;
  }
  .danger-box :global(button:focus-visible) {
    outline-offset: -2px;
  }
  /* The card silhouette clips overlays. Expand its switcher so the confirmation
     and both actions stay inside the frame. */
  :global(.nk-identity-card-frame) .options-popover {
    position: static;
    margin-inline-start: auto;
  }
</style>

<script lang="ts">
  import {
    Archive,
    Cloud,
    FolderKey,
    LayoutGrid,
    Layers3,
    Import,
    KeyRound,
    Menu,
    Monitor,
    Settings,
    X,
  } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { WorkspaceLocation } from '$lib/app/workspace-route'
  import type { VaultState } from '$lib/vault.svelte'
  import { WorkspaceSection } from '$lib/vault/state/ui.svelte'
  import { WorkspaceSectionRoute } from '$lib/vault/ui'

  let {
    vault,
    section,
    vaultName,
    identityName,
    onNavigate,
  }: {
    vault: VaultState
    section: WorkspaceSection
    vaultName: string
    identityName: string
    onNavigate: (section: WorkspaceSection) => void
  } = $props()

  const navigationId = $props.id()
  let expanded = $state(false)
  let toggle: HTMLButtonElement
  const destinations = $derived([
    {
      section: WorkspaceSection.Identities,
      label: vault.t(I18N_KEYS.WorkspaceIdentitiesTitle),
      icon: FolderKey,
    },
    { section: WorkspaceSection.Vault, label: vaultName, icon: Archive },
    {
      section: WorkspaceSection.Import,
      label: vault.t(I18N_KEYS.WorkspaceSectionImport),
      icon: Import,
    },
    {
      section: WorkspaceSection.Overview,
      label: vault.t(I18N_KEYS.WorkspaceSectionOverview),
      icon: LayoutGrid,
    },
    {
      section: WorkspaceSection.Vaults,
      label: vault.t(I18N_KEYS.WorkspaceSectionVaults),
      icon: Layers3,
    },
    {
      section: WorkspaceSection.Devices,
      label: vault.t(I18N_KEYS.WorkspaceSectionDevices),
      icon: Monitor,
    },
    {
      section: WorkspaceSection.Keys,
      label: vault.t(I18N_KEYS.WorkspaceSectionKeys),
      icon: KeyRound,
    },
    {
      section: WorkspaceSection.Sync,
      label: vault.t(I18N_KEYS.WorkspaceSectionSync),
      icon: Cloud,
    },
    {
      section: WorkspaceSection.Settings,
      label: vault.t(I18N_KEYS.WorkspaceSectionSettings),
      icon: Settings,
    },
  ])

  function followLink(destination: WorkspaceSection) {
    return (event: MouseEvent): void => {
      if (
        event.button ||
        event.metaKey ||
        event.ctrlKey ||
        event.shiftKey ||
        event.altKey
      )
        return
      event.preventDefault()
      if (expanded) {
        expanded = false
        toggle.focus()
      }
      onNavigate(destination)
    }
  }
</script>

<nav
  class="workspace-navigation"
  aria-label={vault.t(I18N_KEYS.WorkspaceNavLabel)}
  inert={vault.isSaving}
>
  <button
    class="navigation-toggle"
    type="button"
    bind:this={toggle}
    aria-controls={navigationId}
    aria-expanded={expanded}
    onclick={() => (expanded = !expanded)}
  >
    {#if expanded}<X size={17} aria-hidden="true" />{:else}<Menu
        size={17}
        aria-hidden="true"
      />{/if}
    {vault.t(I18N_KEYS.WorkspaceNavLabel)}
  </button>
  <div class="navigation-links" class:expanded id={navigationId}>
    <p class="identity-name" title={identityName}>{identityName}</p>
    {#each destinations as item (item.section)}
      <a
        href={new WorkspaceLocation(
          new WorkspaceSectionRoute(item.section).route,
        ).path}
        class:management-start={item.section === WorkspaceSection.Overview}
        aria-current={section === item.section ? 'page' : undefined}
        aria-label={item.section === WorkspaceSection.Vault
          ? `${item.label} (${vault.t(I18N_KEYS.WorkspaceVaultEyebrow)})`
          : undefined}
        title={item.label}
        onclick={followLink(item.section)}
      >
        <item.icon size={17} strokeWidth={1.7} aria-hidden="true" />
        <span>{item.label}</span>
      </a>
    {/each}
  </div>
</nav>

<style>
  .workspace-navigation {
    min-width: 0;
    background: var(--workspace-sidebar);
    border-right: 1px solid var(--workspace-line);
  }
  .navigation-links {
    position: sticky;
    top: 4rem;
    display: grid;
    align-content: start;
    gap: 2px;
    padding: 1.25rem 0.625rem;
  }
  .identity-name {
    overflow: hidden;
    margin: 0 0 0.5rem;
    padding-inline: 0.625rem;
    color: var(--workspace-secondary);
    font-size: 0.8125rem;
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  a,
  .navigation-toggle {
    display: flex;
    align-items: center;
    gap: 0.625rem;
    min-width: 0;
    min-height: 36px;
    padding: 0.375rem 0.625rem;
    border-radius: var(--radius);
    color: var(--workspace-secondary);
    font-size: 0.875rem;
    font-weight: 500;
    text-align: start;
  }
  a span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  a :global(svg),
  button :global(svg) {
    flex: none;
  }
  a:hover,
  .navigation-toggle:hover {
    color: var(--workspace-ink);
    background: var(--workspace-hover);
  }
  a[aria-current='page'] {
    color: var(--workspace-ink);
    background: var(--workspace-selected);
  }
  a:focus-visible,
  .navigation-toggle:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: 1px;
  }
  .management-start {
    margin-top: 0.75rem;
  }
  .navigation-toggle {
    display: none;
  }
  @media (width < 64rem) {
    .workspace-navigation {
      border-right: 0;
      border-bottom: 1px solid var(--workspace-line);
      padding: 0.25rem 0.75rem;
    }
    .navigation-toggle {
      display: flex;
      min-height: 44px;
    }
    .navigation-links {
      position: static;
      display: none;
      padding: 0.25rem 0 0.75rem;
    }
    .navigation-links.expanded {
      display: grid;
    }
    a {
      min-height: 44px;
    }
  }
</style>

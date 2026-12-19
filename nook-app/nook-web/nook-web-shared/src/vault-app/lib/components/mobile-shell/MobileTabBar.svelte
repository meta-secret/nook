<!--
The phone shell's labelled bottom tabs. The current tab carries a top edge
and brighter type; a tab that needs attention carries a square mark, named
for screen readers.
-->
<script lang="ts">
  import { Ellipsis, KeyRound, RefreshCw, Vault } from '@lucide/svelte'
  import { I18N_KEYS, type I18nKey } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import { Button } from '$lib/components/ui/button'
  import {
    MOBILE_TABS,
    MobileTab,
    type MobileAttention,
  } from './mobile-shell.svelte'

  let {
    vault,
    current,
    attention,
    onOpen,
  }: {
    vault: VaultState
    current: MobileTab
    attention: MobileAttention
    onOpen: (tab: MobileTab) => void
  } = $props()

  function label(tab: MobileTab): I18nKey {
    switch (tab) {
      case MobileTab.Secrets:
        return I18N_KEYS.WorkspaceMobileTabSecrets
      case MobileTab.Sync:
        return I18N_KEYS.WorkspaceSectionSync
      case MobileTab.Keys:
        return I18N_KEYS.WorkspaceNavShortKeys
      case MobileTab.More:
        return I18N_KEYS.WorkspaceNavMore
    }
  }

  function icon(tab: MobileTab): typeof Vault {
    switch (tab) {
      case MobileTab.Secrets:
        return Vault
      case MobileTab.Sync:
        return RefreshCw
      case MobileTab.Keys:
        return KeyRound
      case MobileTab.More:
        return Ellipsis
    }
  }
</script>

<nav
  class="nk-phone-tabs"
  aria-label={vault.t(I18N_KEYS.WorkspaceMobileTabs)}
  data-testid="mobile-tab-bar"
>
  {#each MOBILE_TABS as tab (tab)}
    {@const Icon = icon(tab)}
    {@const marked = attention.marks(tab)}
    <Button
      variant="plain"
      class="nk-phone-tab"
      aria-current={tab === current ? 'page' : 'false'}
      data-testid="mobile-tab-{tab}"
      data-attention={marked}
      {...tab === MobileTab.More ? { 'data-help-return': true } : {}}
      onclick={() => onOpen(tab)}
    >
      <span class="relative">
        <Icon class="size-5" aria-hidden="true" />
        {#if marked}<span class="nk-phone-mark" aria-hidden="true"></span>{/if}
      </span>
      {#if tab === MobileTab.Sync}
        <span class="sr-only">{vault.t(label(tab))}</span>
        <span aria-hidden="true" class="min-[30rem]:hidden"
          >{vault.t(I18N_KEYS.WorkspaceMobileSyncShort)}</span
        >
        <span aria-hidden="true" class="hidden min-[30rem]:inline"
          >{vault.t(label(tab))}</span
        >
      {:else}
        <span class="max-w-full truncate px-1">{vault.t(label(tab))}</span>
      {/if}
      {#if marked}<span class="sr-only"
          >, {vault.t(I18N_KEYS.WorkspaceMobileAttention)}</span
        >{/if}
    </Button>
  {/each}
</nav>

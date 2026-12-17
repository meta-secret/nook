<!--
Top of the vault list in one row on a shared hairline: the Secrets / Personal
data section switch, the open section carrying its item count, then the search
field and the section's type menu. An empty section shows only the tabs: its
own empty state leads with adding the first item. Adding lives in the vault's
header bar.
-->
<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import { Label } from '$lib/components/ui/label'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { IdCard, Search, Vault } from '@lucide/svelte'
  import type { Component } from 'svelte'
  import { NookSecretTypeFilter, SecretCategory } from '$app-wasm'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    VaultSections,
    type VaultSectionDefinition,
  } from '$lib/vault/secret-sections'
  import VaultTypeFilterMenu from './VaultTypeFilterMenu.svelte'

  let {
    vault,
    definition,
    visibleItemCount,
    sectionEmpty,
    searchPattern = $bindable(''),
    onSelectSection,
    onSelectTypeFilter,
  }: {
    vault: VaultState
    definition: VaultSectionDefinition
    visibleItemCount: number
    sectionEmpty: boolean
    searchPattern?: string
    onSelectSection: (section: SecretCategory) => void
    onSelectTypeFilter: (filter: NookSecretTypeFilter) => void
  } = $props()

  const sections = $derived(
    VaultSections.order.map((section) => VaultSections.definition(section)),
  )

  function sectionIcon(section: SecretCategory): Component {
    switch (section) {
      case SecretCategory.Secrets:
        return Vault
      case SecretCategory.PersonalData:
        return IdCard
    }
  }

  const countLabel = $derived.by(() => {
    switch (vault.secretTotal) {
      case visibleItemCount: {
        const countArgs: Parameters<typeof vault.t>[0] = {
          key: definition.copy.countKey,
          replacements: { count: String(visibleItemCount) },
        }
        return vault.t(countArgs)
      }
      default: {
        const pageCountArgs: Parameters<typeof vault.t>[0] = {
          key: definition.copy.countPageKey,
          replacements: {
            count: String(visibleItemCount),
            total: String(vault.secretTotal),
          },
        }
        return vault.t(pageCountArgs)
      }
    }
  })
</script>

<div class="nk-section-bar" data-testid="secret-search-and-filter">
  <div
    class="nk-section-tabs border-b-0"
    role="tablist"
    aria-label={vault.t(I18N_KEYS.VaultSectionsLabel)}
    data-testid="vault-section-switch"
  >
    {#each sections as section (section.section)}
      {@const Icon = sectionIcon(section.section)}
      <Button
        variant="plain"
        type="button"
        role="tab"
        class="nk-section-tab"
        aria-selected={section.section === definition.section}
        data-testid={`vault-section-${section.testId}`}
        onclick={() => onSelectSection(section.section)}
      >
        <Icon class="size-3.5" />
        {vault.t(section.copy.tabKey)}
        {#if section.section === definition.section && vault.secretTotal > 0}
          <!-- The open section's count; its label says it in full. -->
          <span
            class="nk-tab-count"
            title={countLabel}
            aria-label={countLabel}
            data-testid="vault-secret-count">{vault.secretTotal}</span
          >
        {/if}
      </Button>
    {/each}
  </div>
  {#if !sectionEmpty}
    <div class="nk-filter-bar">
      <Label variant="plain" class="nk-search">
        <Search
          class="pointer-events-none absolute left-3 top-1/2 size-4 -translate-y-1/2 text-muted-foreground"
        />
        <Input
          variant="plain"
          type="search"
          bind:value={searchPattern}
          data-testid="search-secrets"
          placeholder={vault.t(definition.copy.searchKey)}
          aria-label={vault.t(definition.copy.searchKey)}
          class="flex h-9 w-full max-sm:min-h-11 max-sm:text-base rounded-none border-0 bg-transparent py-2 pl-9 pr-3 text-sm focus:outline-hidden"
        />
      </Label>
      <VaultTypeFilterMenu {vault} {definition} onSelect={onSelectTypeFilter} />
    </div>
  {/if}
</div>

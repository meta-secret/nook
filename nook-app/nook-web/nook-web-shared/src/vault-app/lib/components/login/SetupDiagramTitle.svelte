<script lang="ts">
  import { WelcomeHeader } from '../app/welcome-header.svelte'
  import type { Snippet } from 'svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'

  const header = WelcomeHeader.current()
  let { vault, id, utilities }: {
    vault: VaultState
    id?: string
    utilities?: Snippet
  } = $props()
</script>

<div class="welcome-title-row" {@attach header?.attachDiagram}>
  <h1 {id} class="welcome-title" tabindex="-1">{vault.t(I18N_KEYS.FirstRunTitle)}</h1>
  {#if utilities}
    <div class="welcome-title-tools">{@render utilities()}</div>
  {/if}
</div>

<style>
  h1 {
    color: var(--setup-ink);
    text-align: center;
    overflow-wrap: anywhere;
  }
  h1:focus-visible {
    outline: 1px solid var(--setup-rule);
    outline-offset: 3px;
  }
</style>

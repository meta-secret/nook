<!--
Under This site's keyring:vault sections: what the keyring check after an
unlock found, and Connect another keyring as the card's action row. It
starts the connect at once and shows the connect card in place while it
runs; the sections already name every connected keyring and vault.
-->
<script lang="ts">
  import { Button } from '../../../nook-web-shared/src/vault-app/lib/components/ui/button'
  import { Plus } from '@lucide/svelte'
  import {
    I18N_KEYS,
    type I18nKey,
  } from '../../../nook-web-shared/src/generated/i18n-keys'
  import { type ExtensionI18n, extensionLocaleCatalog } from '../lib/i18n'
  import type { KeyringSync } from '../popup/popup-app-state'
  import SidePanelConnectCard from './SidePanelConnectCard.svelte'
  import SidePanelKeyringSync from './SidePanelKeyringSync.svelte'
  import {
    SidePanelConnectCardPlacement,
    type SidePanelConnect,
    type SidePanelTabPointer,
  } from './side-panel-connect-state'

  type SidePanelConnectionsProps = {
    readonly i18n: ExtensionI18n
    readonly keyringSync: KeyringSync
    readonly connect: SidePanelConnect
    /** Where the Nook tab is from the panel, for the card's tab guide. */
    readonly pointer: SidePanelTabPointer
    /** The connect card is open under the sections. */
    readonly cardShown: boolean
    readonly onconnect: () => void
    readonly onfocustab: () => void
    readonly onclose: () => void
  }

  let {
    i18n,
    keyringSync,
    connect,
    pointer,
    cardShown,
    onconnect,
    onfocustab,
    onclose,
  }: SidePanelConnectionsProps = $props()

  function translatePlain(key: I18nKey): string {
    return i18n.t(extensionLocaleCatalog.plainExtensionTranslation(key))
  }
</script>

<div
  class="side-panel-section side-panel-connections"
  data-testid="side-panel-connections"
>
  {#if cardShown}
    <SidePanelConnectCard
      {i18n}
      placement={SidePanelConnectCardPlacement.Another}
      {connect}
      {pointer}
      {keyringSync}
      {onconnect}
      {onfocustab}
      {onclose}
    />
  {:else}
    <SidePanelKeyringSync {i18n} {keyringSync} />
    <!-- Secondary to everything above it: a quiet text action. -->
    <Button
      variant="plain"
      class="side-panel-quiet-action"
      data-testid="side-panel-connect"
      onclick={onconnect}
    >
      <Plus size={14} aria-hidden="true" />
      {translatePlain(I18N_KEYS.ExtensionActionConnectAnother)}
    </Button>
  {/if}
</div>

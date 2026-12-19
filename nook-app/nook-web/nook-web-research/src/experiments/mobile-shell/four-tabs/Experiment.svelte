<!-- Shell A: four labelled tabs — Secrets, Sync, Keys, More. The header leads
with the keyring switcher, then Lock and a vault menu. The local-only banner
opens the Sync tab's journey. -->
<script lang="ts">
  import {
    Ellipsis,
    EllipsisVertical,
    Fingerprint,
    KeyRound,
    Lock as LockIcon,
    RefreshCw,
  } from '@lucide/svelte'
  import type { ExperimentProps } from '../../index'
  import AddSecretDock from '../_shared/AddSecretDock.svelte'
  import ErasedPage from '../_shared/ErasedPage.svelte'
  import Frame from '../_shared/Frame.svelte'
  import IconButton from '../_shared/IconButton.svelte'
  import LocalBanner from '../_shared/LocalBanner.svelte'
  import LockedPage from '../_shared/LockedPage.svelte'
  import MainHeader from '../_shared/MainHeader.svelte'
  import PageHeader from '../_shared/PageHeader.svelte'
  import SecretsView from '../_shared/SecretsView.svelte'
  import SharedPage from '../_shared/SharedPage.svelte'
  import Sheets from '../_shared/Sheets.svelte'
  import TabBar from '../_shared/TabBar.svelte'
  import { Lock, Recovery, Screen, Sheet, SyncStage } from '../_shared/model'
  import { Shell } from '../_shared/shell.svelte'
  import type { Tab } from '../_shared/tab'

  let { navigate }: ExperimentProps = $props()

  const shell = new Shell(Screen.Secrets)
  const tabs: readonly Tab[] = [
    {
      screen: Screen.Secrets,
      label: 'Secrets',
      icon: KeyRound,
      attention: () => false,
    },
    {
      screen: Screen.Sync,
      label: 'Sync',
      icon: RefreshCw,
      attention: (state) => state.sync === SyncStage.LocalOnly,
    },
    {
      screen: Screen.Keys,
      label: 'Keys',
      icon: Fingerprint,
      attention: (state) => state.recovery === Recovery.NotSaved,
    },
    {
      screen: Screen.More,
      label: 'More',
      icon: Ellipsis,
      attention: () => false,
    },
  ]
</script>

<Frame {navigate} title="Mobile shell A · four tabs" testid="shell-a">
  {#if shell.lock === Lock.Locked}
    <LockedPage {shell} />
  {:else if shell.screen === Screen.Erased}
    <ErasedPage {shell} />
  {:else}
    {#if shell.atRoot}
      <MainHeader {shell}>
        {#snippet actions()}
          <IconButton
            icon={LockIcon}
            label="Lock"
            testid="header-lock"
            onclick={() => shell.lockNow()}
          />
          <IconButton
            icon={EllipsisVertical}
            label="Vault actions"
            testid="header-menu"
            onclick={() => shell.show(Sheet.VaultMenu)}
          />
        {/snippet}
      </MainHeader>
    {:else}
      <PageHeader {shell} />
    {/if}
    {#if shell.screen === Screen.Secrets}
      <LocalBanner {shell} onOpen={() => shell.tab(Screen.Sync)} />
      <SecretsView {shell} chips={true} />
      <AddSecretDock {shell} />
    {:else}
      <SharedPage {shell} />
    {/if}
    {#if shell.atRoot}
      <TabBar {shell} {tabs} />
    {/if}
  {/if}
  <Sheets {shell} />
</Frame>

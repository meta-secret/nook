<!-- Shell B: three labelled tabs — Secrets, Sync, Keys. Settings leave the tab
bar: the header's ⋮ opens More as a full page with a Back box. -->
<script lang="ts">
  import {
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
  import { Lock, Recovery, Screen, SyncStage } from '../_shared/model'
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
  ]
</script>

<Frame {navigate} title="Mobile shell B · three tabs" testid="shell-b">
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
            label="More"
            testid="header-menu"
            onclick={() => shell.open(Screen.More)}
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

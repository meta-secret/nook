<!-- Shell C: no tab bar. Home picks a vault; a vault opens full-screen with
its action dock. Sync, Keys and More are header buttons that open full
pages. -->
<script lang="ts">
  import {
    EllipsisVertical,
    Fingerprint,
    FolderPlus,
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
  import { Lock, Recovery, Screen, Sheet, SyncStage } from '../_shared/model'
  import { mobile } from '../_shared/mobile-ui'
  import { Shell } from '../_shared/shell.svelte'
  import VaultPicker from './VaultPicker.svelte'

  let { navigate }: ExperimentProps = $props()

  const shell = new Shell(Screen.Vaults)
</script>

<Frame {navigate} title="Mobile shell C · vault picker" testid="shell-c">
  {#if shell.lock === Lock.Locked}
    <LockedPage {shell} />
  {:else if shell.screen === Screen.Erased}
    <ErasedPage {shell} />
  {:else if shell.screen === Screen.Vaults}
    <MainHeader {shell}>
      {#snippet actions()}
        <IconButton
          icon={RefreshCw}
          label="Sync"
          testid="header-sync"
          attention={shell.sync === SyncStage.LocalOnly}
          onclick={() => shell.open(Screen.Sync)}
        />
        <IconButton
          icon={Fingerprint}
          label="Keys"
          testid="header-keys"
          attention={shell.recovery === Recovery.NotSaved}
          onclick={() => shell.open(Screen.Keys)}
        />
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
    <LocalBanner {shell} onOpen={() => shell.open(Screen.Sync)} />
    <VaultPicker {shell} />
    <div class={mobile.dock}>
      <button type="button" class={mobile.lead} data-testid="new-vault">
        <FolderPlus class="size-5" aria-hidden="true" /> New vault
      </button>
    </div>
  {:else if shell.screen === Screen.Vault}
    <PageHeader {shell}>
      {#snippet actions()}
        <IconButton
          icon={EllipsisVertical}
          label="Vault actions"
          testid="vault-menu"
          onclick={() => shell.show(Sheet.VaultMenu)}
        />
      {/snippet}
    </PageHeader>
    <div class="shrink-0 px-5 pb-3">
      <p class={mobile.eyebrow}>Vault · {shell.keyring.name}</p>
      <h1 class={mobile.title}>{shell.vault.name}</h1>
    </div>
    <SecretsView {shell} chips={false} />
    <AddSecretDock {shell} />
  {:else}
    <PageHeader {shell} />
    <SharedPage {shell} />
  {/if}
  <Sheets {shell} />
</Frame>

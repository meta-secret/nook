<!-- Sync and protection: the hero journey from this browser to a cloud and
on to other devices, with one lead for the next leg and a smaller boxed
alternative. -->
<script lang="ts">
  import { Cloud, FileDown, Smartphone } from '@lucide/svelte'
  import Heading from './Heading.svelte'
  import Journey from './Journey.svelte'
  import { SyncStage } from './model'
  import { mobile } from './mobile-ui'
  import type { Shell } from './shell.svelte'

  let { shell }: { shell: Shell } = $props()

  const copy = $derived(
    shell.sync === SyncStage.LocalOnly
      ? {
          title: 'Only in this browser',
          sub: 'Clearing site data erases it. Keep a copy in your cloud.',
          lead: 'Connect Google Drive',
        }
      : shell.sync === SyncStage.Cloud
        ? {
            title: 'Kept in Google Drive',
            sub: 'Open this keyring on your phone or another computer.',
            lead: 'Add a device',
          }
        : {
            title: 'On 2 devices',
            sub: 'Each device unlocks with its own Passphrase.',
            lead: 'Add another device',
          },
  )
</script>

<div class="flex min-h-0 flex-1 flex-col">
  <div class="min-h-0 flex-1 overflow-y-auto px-5 pt-2 pb-6">
    <Heading
      eyebrow="Sync · {shell.keyring.name}"
      title={copy.title}
      sub={copy.sub}
    />
    <div class="bg-[#141618] px-2 pt-6 pb-5" data-testid="sync-journey">
      <Journey stage={shell.sync} />
    </div>
    {#if shell.sync !== SyncStage.LocalOnly}
      <div class="mt-px {mobile.plate} flex items-center gap-3">
        <Cloud class="size-4 text-[#80858c]" aria-hidden="true" />
        <span class="flex-1 text-[14px]">Google Drive › Nook</span>
        <span class="font-mono text-[11px] text-[#9cc3a4]">Up to date</span>
      </div>
    {/if}
  </div>
  <div class="{mobile.dock} flex flex-col gap-2.5">
    <button
      type="button"
      class={mobile.lead}
      data-testid="sync-lead"
      onclick={() => shell.advanceSync()}
    >
      {#if shell.sync === SyncStage.LocalOnly}
        <Cloud class="size-5" aria-hidden="true" />
      {:else}
        <Smartphone class="size-5" aria-hidden="true" />
      {/if}
      {copy.lead}
    </button>
    {#if shell.sync === SyncStage.LocalOnly}
      <button
        type="button"
        class="{mobile.alt} min-w-40 self-center"
        data-testid="sync-alt"
      >
        <FileDown class="size-3.5" aria-hidden="true" /> Save a backup file instead
      </button>
    {/if}
  </div>
</div>

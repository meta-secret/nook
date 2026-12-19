<!-- One secret as its own page: what it is, where it lives, and copying its
most used value as the lead. Editing is the smaller alternative. -->
<script lang="ts">
  import { Copy, PencilLine } from '@lucide/svelte'
  import Heading from './Heading.svelte'
  import { SecretKind } from './model'
  import { kindInfo, vaultById } from './seed'
  import { mobile } from './mobile-ui'
  import type { Shell } from './shell.svelte'

  let { shell }: { shell: Shell } = $props()

  const secret = $derived(shell.secret)
  const info = $derived(kindInfo(secret.kind))
  const vaultName = $derived(vaultById[secret.vaultId].name)
</script>

<div class="flex min-h-0 flex-1 flex-col">
  <div class="min-h-0 flex-1 overflow-y-auto px-5 pt-2 pb-6">
    <Heading eyebrow="{info.label} · {vaultName}" title={secret.name} />
    <dl class="flex flex-col gap-px">
      <div class={mobile.plate}>
        <dt class={mobile.field}>
          {secret.kind === SecretKind.Login ? 'Username' : 'Identifier'}
        </dt>
        <dd class="mt-1 truncate font-mono text-[14px]">{secret.detail}</dd>
      </div>
      <div class={mobile.plate}>
        <dt class={mobile.field}>Secret</dt>
        <dd class="mt-1 font-mono text-[14px] tracking-[0.2em] text-[#a4a8ae]">
          ••••••••••••
        </dd>
      </div>
    </dl>
  </div>
  <div class="{mobile.dock} flex items-center gap-2.5">
    <button type="button" class={mobile.lead} data-testid="secret-copy">
      <Copy class="size-5" aria-hidden="true" />
      {info.copy}
    </button>
    <button type="button" class={mobile.alt} data-testid="secret-edit">
      <PencilLine class="size-3.5" aria-hidden="true" /> Edit
    </button>
  </div>
</div>

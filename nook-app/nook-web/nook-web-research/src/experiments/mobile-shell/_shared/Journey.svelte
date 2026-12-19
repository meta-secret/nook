<!-- The sync hero journey: where the keyring is kept, drawn as nodes joined
by connectors. A finished leg is a solid titanium line; the leg still ahead
is dotted. The next node carries the titanium edge. -->
<script lang="ts">
  import { Check, Cloud, Laptop, Smartphone } from '@lucide/svelte'
  import { NodeState, journeyStates } from './journey'
  import type { SyncStage } from './model'

  let { stage }: { stage: SyncStage } = $props()

  const nodes = $derived.by(() => {
    const [browser, cloud, devices] = journeyStates(stage)
    return [
      {
        label: 'This browser',
        icon: Laptop,
        state: browser,
        legDone: cloud === NodeState.Done,
      },
      {
        label: 'Your cloud',
        icon: Cloud,
        state: cloud,
        legDone: devices === NodeState.Done,
      },
      {
        label: 'Other devices',
        icon: Smartphone,
        state: devices,
        legDone: false,
      },
    ]
  })
</script>

<ol class="grid grid-cols-3" aria-label="Where your keyring is kept">
  {#each nodes as node, index (node.label)}
    {@const state = node.state}
    <li
      class="relative flex flex-col items-center gap-2.5 text-center"
      data-testid="journey-{state}"
      aria-current={state === NodeState.Next ? 'step' : 'false'}
    >
      {#if index < nodes.length - 1}
        <span
          class="absolute top-[26px] h-0 {node.legDone
            ? 'border-t-2 border-[#8fa3c0]!'
            : 'border-t-2 border-dotted border-[#4a5058]!'}"
          style="left: calc(50% + 34px); right: calc(-50% + 34px)"
          aria-hidden="true"
        ></span>
      {/if}
      <span
        class="relative grid size-[52px] place-items-center [clip-path:polygon(0_0,80%_0,100%_20%,100%_100%,0_100%)] {state ===
        NodeState.Done
          ? 'bg-[#23272b] text-[#e9e8e4]'
          : state === NodeState.Next
            ? 'bg-[#1a1d20] text-[#c9d3e0] shadow-[inset_0_0_0_2px_#8fa3c0]'
            : 'bg-[#16191c] text-[#4a5058]'}"
      >
        <node.icon class="size-[22px]" aria-hidden="true" />
      </span>
      <span
        class="text-[13px] leading-tight font-medium {state === NodeState.Later
          ? 'text-[#5d6268]'
          : 'text-[#d6d5d1]'}">{node.label}</span
      >
      <span
        class="flex h-4 items-center gap-1 font-mono text-[10px] tracking-[0.12em] uppercase {state ===
        NodeState.Done
          ? 'text-[#9cc3a4]'
          : state === NodeState.Next
            ? 'text-[#8fa3c0]'
            : 'text-[#4a5058]'}"
      >
        {#if state === NodeState.Done}
          <Check class="size-3" aria-hidden="true" /> Kept
        {:else if state === NodeState.Next}
          Next
        {:else}
          Later
        {/if}
      </span>
    </li>
  {/each}
</ol>

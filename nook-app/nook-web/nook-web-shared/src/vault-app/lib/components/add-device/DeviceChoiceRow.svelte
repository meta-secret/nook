<!-- A whole-row radio for the sender's recipient and the receiver's vault.
     The native input owns the name, checked state and keyboard interaction. -->
<script lang="ts">
  import type { Snippet } from 'svelte'
  import type { HTMLInputAttributes } from 'svelte/elements'
  import { Label } from '$lib/components/ui/label'

  type ChoiceProps = Omit<HTMLInputAttributes, 'type' | 'children'> & {
    name: string
    checked: boolean
    children: Snippet
  }

  let { class: rowClass, children, name, checked, ...input }: ChoiceProps = $props()
</script>

<Label
  variant="plain"
  class={[
    'relative grid grid-cols-[auto_minmax(0,1fr)_auto] items-center gap-3.5 py-2 pr-4 pl-3 has-focus-visible:outline-2 has-focus-visible:-outline-offset-2 has-focus-visible:outline-[var(--setup-signal)]',
    rowClass,
  ]}
>
  <input
    type="radio"
    {name}
    {checked}
    {...input}
    class="absolute inset-0 m-0 size-full cursor-[inherit] opacity-0"
  />
  {@render children()}
  <span class="indicator" aria-hidden="true"></span>
</Label>

<style>
  .indicator {
    display: grid;
    place-items: center;
    width: 1.125rem;
    height: 1.125rem;
    border: 1px solid var(--setup-quiet);
  }
  input:checked ~ .indicator {
    border-color: var(--setup-ink);
  }
  input:checked ~ .indicator::after {
    content: '';
    width: 0.5rem;
    height: 0.5rem;
    background: var(--setup-ink);
  }
  :global(.blocked) > .indicator {
    border-style: dashed;
    opacity: 0.5;
  }
</style>

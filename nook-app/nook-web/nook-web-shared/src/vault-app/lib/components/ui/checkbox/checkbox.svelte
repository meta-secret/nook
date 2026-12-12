<script lang="ts">
  import type { HTMLInputAttributes } from 'svelte/elements'

  type CheckboxProps = Omit<HTMLInputAttributes, 'type' | 'checked'> & {
    ref?: ReturnType<typeof $state<HTMLInputElement>>
    checked?: boolean
  }

  let { ref = $bindable(), checked = $bindable(), ...restProps }: CheckboxProps = $props()
</script>

<input bind:this={ref} type="checkbox" {...restProps} bind:checked />

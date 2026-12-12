<script lang="ts">
  import type { HTMLInputAttributes } from 'svelte/elements'

  type CheckboxProps = Omit<HTMLInputAttributes, 'type' | 'checked' | 'defaultChecked'> & {
    defaultChecked?: boolean
    checked?: boolean
  }

  let {
    defaultChecked = false,
    checked = $bindable(defaultChecked),
    ...restProps
  }: CheckboxProps = $props()
</script>

<input type="checkbox" {...restProps} {defaultChecked} bind:checked />

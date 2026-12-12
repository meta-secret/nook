<script lang="ts">
  import { Search } from '@lucide/svelte'
  import type { HTMLInputAttributes } from 'svelte/elements'
  import { Input } from '../../../nook-web-shared/src/vault-app/lib/components/ui/input'
  import { Label } from '../../../nook-web-shared/src/vault-app/lib/components/ui/label'

  interface PickerSearchProps extends Pick<HTMLInputAttributes, 'disabled'> {
    readonly id: string
    readonly label: string
    readonly placeholder: string
    query: string
  }

  let {
    id,
    label,
    placeholder,
    disabled,
    query = $bindable(''),
  }: PickerSearchProps = $props()

  function focusSearch(input: HTMLElement): void {
    input.focus()
  }
</script>

<Label variant="plain" for={id}>{label}</Label>
<span class="picker-filter">
  <Search aria-hidden="true" size={18} />
  <Input
    variant="plain"
    {id}
    data-testid={id}
    type="search"
    bind:value={query}
    {disabled}
    maxlength={200}
    autocomplete="off"
    {placeholder}
    {@attach focusSearch}
  />
</span>

<script lang="ts">
  import { Input, InputOwnership } from '$lib/components/ui/input'
  import { Label } from '$lib/components/ui/label'
  import type { ImportPasswordField } from './import-panel'

  let {
    field,
    label,
    hint,
    placeholder,
    disabled,
    testId,
  }: {
    field: ImportPasswordField
    label: string
    hint: string
    placeholder?: string
    disabled: boolean
    testId: string
  } = $props()

  const fieldId = $props.id()
  const hintId = fieldId + '-hint'
</script>

<div class="space-y-2 text-sm font-medium text-foreground">
  <Label variant="block" for={fieldId}>{label}</Label>
  <!-- ImportPasswordField owns reading and clearing the DOM value. -->
  <Input
    ownership={InputOwnership.DOM}
    variant="rounded"
    {@attach field.attach}
    type="password"
    id={fieldId}
    autocomplete="off"
    data-testid={testId}
    aria-describedby={hintId}
    {placeholder}
    {disabled}
    class="block rounded-lg border-border text-foreground placeholder:text-muted-foreground"
  />
  <p id={hintId} class="text-xs font-normal text-muted-foreground">
    {hint}
  </p>
</div>

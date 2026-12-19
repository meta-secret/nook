<script lang="ts">
  import { onMount } from 'svelte'
  import { Button } from '$lib/components/ui/button'

  let {
    message,
    cancelLabel,
    confirmLabel,
    cancelId,
    confirmId,
    disabled,
    onCancel,
    onConfirm,
  }: {
    message: string
    cancelLabel: string
    confirmLabel: string
    cancelId: string
    confirmId: string
    disabled: boolean
    onCancel: () => void
    onConfirm: () => void
  } = $props()

  const id = $props.id()
  onMount(() => document.getElementById(id)?.focus())
</script>

<fieldset class="grid min-w-0 gap-2 border-t border-destructive/40 pt-3">
  <legend class="sr-only">{confirmLabel}</legend>
  <p
    id="{id}-warning"
    class="text-start text-sm text-foreground [overflow-wrap:anywhere]"
  >
    {message}
  </p>
  <Button
    {id}
    variant="outline"
    class="h-auto min-h-11 whitespace-normal border-2 border-dotted border-foreground/60"
    data-testid={cancelId}
    aria-describedby="{id}-warning"
    onclick={onCancel}>{cancelLabel}</Button
  >
  <Button
    variant="destructive"
    class="h-auto min-h-11 whitespace-normal"
    data-testid={confirmId}
    aria-describedby="{id}-warning"
    {disabled}
    onclick={onConfirm}>{confirmLabel}</Button
  >
</fieldset>

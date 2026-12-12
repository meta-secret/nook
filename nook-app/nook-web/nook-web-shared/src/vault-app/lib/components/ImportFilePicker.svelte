<script lang="ts">
  import { Input } from '$lib/components/ui/input'
  import { Label } from '$lib/components/ui/label'
  import { FileCheck2, FolderOpen, Upload } from '@lucide/svelte'

  let { label, action, filename, accept, disabled, testId, onchange }: {
    label: string
    action: string
    filename: string
    accept: string
    disabled: boolean
    testId: string
    onchange: (event: Event) => void
  } = $props()
</script>

<Label variant="plain" class="relative flex min-h-24 cursor-pointer flex-wrap items-center gap-3 rounded-sm border border-dashed border-input bg-background px-4 py-3 hover:border-foreground/60 focus-within:outline-2 focus-within:outline-offset-2 has-[:disabled]:cursor-default has-[:disabled]:opacity-60">
  <Input
    variant="plain"
    type="file"
    class="absolute inset-0 z-10 h-full w-full cursor-pointer opacity-0 disabled:cursor-default"
    {accept}
    {disabled}
    {onchange}
    data-testid={testId}
    aria-label={label}
  />
  {#if filename}
    <FileCheck2 class="size-5 shrink-0" aria-hidden="true" />
  {:else}
    <Upload class="size-11 shrink-0 border border-border bg-muted p-2.5 text-foreground" aria-hidden="true" />
  {/if}
  <span class="min-w-0 flex-1 basis-32">
    <span class="block break-words text-base font-semibold">{filename || label}</span>
    <span class="mt-1 inline-block border border-border bg-muted px-2 font-mono text-xs text-muted-foreground">{accept.split(',').filter(format => format.startsWith('.')).join(' · ')}</span>
  </span>
  <span class="inline-flex items-center gap-2 rounded-sm border border-input px-3 py-2 text-sm font-medium">
    <FolderOpen class="size-4" aria-hidden="true" />{action}
  </span>
</Label>

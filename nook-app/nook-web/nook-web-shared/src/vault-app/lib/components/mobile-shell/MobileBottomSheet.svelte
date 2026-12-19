<!--
A short choice over the phone shell: a scrim that closes it, a grab bar, a
title and the sheet's own content. Escape and the scrim close it; focus
stays inside while it is open.
-->
<script lang="ts">
  import { Dialog as DialogPrimitive } from 'bits-ui'
  import { X } from '@lucide/svelte'
  import type { Snippet } from 'svelte'

  let {
    open,
    closeLabel,
    ownHeader = false,
    title,
    testId,
    onClose,
    children,
  }: {
    open: boolean
    closeLabel: string
    ownHeader?: boolean
    title: string
    testId: string
    onClose: () => void
    children: Snippet
  } = $props()
</script>

<DialogPrimitive.Root
  {open}
  onOpenChange={(next: boolean) => {
    if (!next) onClose()
  }}
>
  <DialogPrimitive.Portal>
    <DialogPrimitive.Overlay
      class="fixed inset-0 z-50 bg-black/55 animate-in fade-in duration-150"
      data-testid="mobile-sheet-scrim"
    />
    <DialogPrimitive.Content
      class="nk-phone-sheet motion-safe:animate-in motion-safe:slide-in-from-bottom-4 duration-200"
      data-testid={testId}
    >
      <span class="nk-phone-sheet-grab" aria-hidden="true"></span>
      <div
        class={ownHeader
          ? 'sr-only'
          : 'flex items-center justify-between gap-3'}
      >
        <DialogPrimitive.Title
          class="text-lg leading-tight font-semibold tracking-[-0.01em]"
        >
          {title}
        </DialogPrimitive.Title>
        {#if !ownHeader}
          <DialogPrimitive.Close
            class="inline-flex size-11 shrink-0 items-center justify-center hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring"
            aria-label={closeLabel}
          >
            <X class="size-5" aria-hidden="true" />
          </DialogPrimitive.Close>
        {/if}
      </div>
      {@render children()}
    </DialogPrimitive.Content>
  </DialogPrimitive.Portal>
</DialogPrimitive.Root>

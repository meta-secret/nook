<script lang="ts">
  import type { Snippet } from 'svelte'
  import type { Attachment } from 'svelte/attachments'
  import MobilePageHeader from './MobilePageHeader.svelte'

  let { backLabel, title, testId, onClose, children }: {
    backLabel: string
    title: string
    testId: string
    onClose: () => void
    children: Snippet
  } = $props()

  const enter: Attachment<HTMLElement> = (page) => {
    document.documentElement.scrollTop = 0
    page.querySelector('h1')?.focus()
  }

  function escape(event: KeyboardEvent): void {
    if (event.key !== 'Escape' || event.defaultPrevented) return
    event.preventDefault()
    onClose()
  }
</script>

<svelte:window onkeydown={escape} />

<section class="nk-phone-choice" data-testid={testId} {@attach enter}>
  <MobilePageHeader {title} {backLabel} onBack={onClose} />
  <div class="grid min-w-0 grid-cols-1 gap-4 px-4 pt-4 pb-6">
    {@render children()}
  </div>
</section>

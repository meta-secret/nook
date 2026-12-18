<script lang="ts">
  import { LockKeyhole } from '@lucide/svelte'

  let visible = $state(false)

  function observe(track: HTMLElement) {
    if (typeof IntersectionObserver !== 'function') return
    let inView = false
    function update() {
      visible = inView && !document.hidden
    }
    const observer = new IntersectionObserver((entries) => {
      for (const entry of entries) inView = entry.isIntersecting
      update()
    })
    observer.observe(track)
    document.addEventListener('visibilitychange', update)
    return () => {
      observer.disconnect()
      document.removeEventListener('visibilitychange', update)
    }
  }
</script>

<span class="sync-track" aria-hidden="true" {@attach observe}>
  <span class="packet" class:visible>
    <LockKeyhole size={13} strokeWidth={2.5} />
  </span>
</span>

<style>
  .sync-track {
    position: relative;
    /* Both links and the cloud between them: the cloud sits at the middle. */
    grid-column: 2 / 5;
    grid-row: 1;
    pointer-events: none;
  }
  .packet {
    display: none;
  }
  @media (prefers-reduced-motion: no-preference) {
    .packet {
      --source: calc(var(--connector-inset) + 6px);
      --before-cloud: calc(50% - var(--cloud-size) / 2 - var(--connector-inset) - 6px);
      --after-cloud: calc(50% + var(--cloud-size) / 2 + var(--connector-inset) + 6px);
      --target: calc(100% - var(--connector-inset) - 6px);
      display: grid;
      position: absolute;
      top: 50%;
      translate: -50% -50%;
      padding: 2px;
      border-radius: 50%;
      background: var(--setup-canvas);
      color: var(--setup-ink);
      animation: transfer 19s linear infinite paused;
    }
    .packet.visible {
      animation-play-state: running;
    }
  }
  /* Each half is 2.1s per link, 0.3s inside the cloud and 5s at rest. */
  @keyframes transfer {
    0%,
    73.68421%,
    100% {
      left: var(--source);
      opacity: 0;
    }
    1.52632%,
    9.52632%,
    14.15789%,
    22.15789%,
    51.52632%,
    59.52632%,
    64.15789%,
    72.15789% {
      opacity: 1;
    }
    11.05263%,
    62.63158% {
      left: var(--before-cloud);
      opacity: 0;
    }
    12.63158%,
    61.05263% {
      left: var(--after-cloud);
      opacity: 0;
    }
    23.68421%,
    50% {
      left: var(--target);
      opacity: 0;
    }
  }
</style>

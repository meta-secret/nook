<script lang="ts">
  import { LockKeyhole } from '@lucide/svelte'

  let visible = $state(false)

  function observe(track: HTMLElement) {
    if (typeof IntersectionObserver === 'undefined') return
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
    grid-column: 1 / -1;
    grid-row: 1;
    pointer-events: none;
  }
  .packet {
    display: none;
  }
  @media (prefers-reduced-motion: no-preference) {
    .packet {
      --source: calc(var(--device-width) + 10px);
      --before-cloud: calc(50% - var(--cloud-size) / 2 - 10px);
      --after-cloud: calc(50% + var(--cloud-size) / 2 + 10px);
      --target: calc(100% - var(--destination-width) - 10px);
      display: grid;
      position: absolute;
      top: 50%;
      translate: -50% -50%;
      padding: 2px;
      border-radius: 50%;
      background: var(--setup-canvas);
      color: var(--setup-ink);
      animation: transfer 29s linear infinite paused;
    }
    .packet.visible {
      animation-play-state: running;
    }
  }
  /* Each half is 2.1s per link, 0.3s inside the cloud and 10s at rest. */
  @keyframes transfer {
    0%,
    65.52%,
    100% {
      left: var(--source);
      opacity: 0;
    }
    1%,
    6.24%,
    9.28%,
    14.52%,
    51%,
    56.24%,
    59.28%,
    64.52% {
      opacity: 1;
    }
    7.24%,
    58.28% {
      left: var(--before-cloud);
      opacity: 0;
    }
    8.28%,
    57.24% {
      left: var(--after-cloud);
      opacity: 0;
    }
    15.52%,
    50% {
      left: var(--target);
      opacity: 0;
    }
  }
</style>

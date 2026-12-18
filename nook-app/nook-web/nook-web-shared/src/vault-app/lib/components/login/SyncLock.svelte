<script lang="ts">
  import { LockKeyhole } from '@lucide/svelte'
  import { SyncLeg } from './sync-leg'

  let { leg }: { leg: SyncLeg } = $props()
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
  <span
    class="packet"
    class:visible
    class:to-cloud={leg === SyncLeg.ToCloud}
    class:from-cloud={leg === SyncLeg.FromCloud}
  >
    <LockKeyhole size={13} strokeWidth={2.5} />
  </span>
</span>

<style>
  /* The track is its link, so the packet's stops follow the link's ends
     wherever the layout places the cloud. */
  .sync-track {
    position: absolute;
    inset: 0;
    pointer-events: none;
  }
  .packet {
    display: none;
  }
  @media (prefers-reduced-motion: no-preference) {
    .packet {
      --start: 6px;
      --end: calc(100% - 6px);
      display: grid;
      position: absolute;
      top: 50%;
      translate: -50% -50%;
      padding: 2px;
      border-radius: 50%;
      background: var(--setup-canvas);
      color: var(--setup-ink);
      opacity: 0;
      animation: 19s linear infinite paused;
    }
    .packet.to-cloud {
      animation-name: to-cloud;
    }
    .packet.from-cloud {
      animation-name: from-cloud;
    }
    .packet.visible {
      animation-play-state: running;
    }
  }
  /* One cycle carries the lock out to the other devices and back: 2.1s per
     link, 0.3s inside the cloud and 5s at rest at each end. */
  @keyframes to-cloud {
    0%,
    73.68421%,
    100% {
      left: var(--start);
      opacity: 0;
    }
    1.52632%,
    9.52632%,
    64.15789%,
    72.15789% {
      opacity: 1;
    }
    11.05263%,
    62.63158% {
      left: var(--end);
      opacity: 0;
    }
  }
  @keyframes from-cloud {
    0%,
    12.63158%,
    61.05263%,
    100% {
      left: var(--start);
      opacity: 0;
    }
    14.15789%,
    22.15789%,
    51.52632%,
    59.52632% {
      opacity: 1;
    }
    23.68421%,
    50% {
      left: var(--end);
      opacity: 0;
    }
  }
</style>

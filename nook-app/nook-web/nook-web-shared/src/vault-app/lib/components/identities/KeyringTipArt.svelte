<script lang="ts">
  let { passkey }: { passkey: boolean } = $props()
  const id = $props.id()
</script>

<svg
  viewBox="0 0 180 155"
  width="100%"
  height="100%"
  aria-hidden="true"
  focusable="false"
  style="color: var(--primary)"
>
  <defs>
    <pattern id="{id}-dots" width="8" height="8" patternUnits="userSpaceOnUse">
      <circle cx="2" cy="2" r="0.9" fill="currentColor" />
    </pattern>
    <radialGradient id="{id}-fade">
      <stop offset="0.3" stop-color="white" stop-opacity="0.04" />
      <stop offset="0.67" stop-color="white" stop-opacity="0.19" />
      <stop offset="1" stop-color="white" stop-opacity="0" />
    </radialGradient>
    <mask id="{id}-field">
      <rect width="180" height="155" fill="url(#{id}-fade)" />
    </mask>
    <linearGradient
      id="{id}-ink"
      x2="0.6"
      y2="1"
      gradientUnits="objectBoundingBox"
    >
      <stop stop-color="currentColor" stop-opacity="0.43" />
      <stop offset="0.54" stop-color="currentColor" stop-opacity="0.88" />
      <stop offset="1" stop-color="currentColor" stop-opacity="0.56" />
    </linearGradient>
  </defs>

  <rect
    width="180"
    height="155"
    fill="url(#{id}-dots)"
    mask="url(#{id}-field)"
  />
  <g
    fill="none"
    stroke="url(#{id}-ink)"
    stroke-width="3.8"
    stroke-linecap="round"
    stroke-dasharray="0 6"
  >
    {#if passkey}
      <g transform="rotate(12 90 77)">
        <path d="M33 71C33 36 57 12 90 12C110 12 126 21 136 35" />
        <path d="M142 46C152 69 142 86 153 99" />
        <path d="M30 96C39 88 42 80 42 68C42 49 52 34 68 26" />
        <path d="M80 22C111 16 138 38 138 69C138 90 141 100 148 106" />
        <path
          d="M34 105C48 94 51 84 51 68C51 46 68 30 90 30C113 30 129 47 129 69"
        />
        <path d="M130 81C131 96 135 107 143 114" />
        <path d="M41 113C54 103 59 91 60 79" />
        <path
          d="M60 67C61 51 73 39 90 39C108 39 120 52 120 70C120 95 125 111 136 122"
        />
        <path
          d="M49 120C64 106 69 89 69 69C69 57 78 48 90 48C102 48 111 57 111 70"
        />
        <path d="M111 82C112 101 118 119 129 129" />
        <path
          d="M58 127C70 114 78 93 78 70C78 53 102 53 102 70C102 86 103 96 105 105"
        />
        <path d="M108 116Q113 128 120 135" />
        <path
          d="M68 133C82 115 87 93 87 71Q87 65 90 65Q93 65 93 71C93 101 98 124 111 139"
        />
        <path d="M79 137Q86 127 90 113Q92 128 101 141" />
      </g>
    {:else}
      <path
        d="M54 58V50A36 36 0 0 1 126 50V58"
        pathLength="22"
        stroke-dasharray="0 1"
      />
      <path
        d="M64 58V50A26 26 0 0 1 116 50V58"
        pathLength="16"
        stroke-dasharray="0 1"
      />
      <rect
        x="38"
        y="64"
        width="104"
        height="72"
        rx="13"
        pathLength="58"
        stroke-dasharray="0 1"
      />
      <rect
        x="47"
        y="73"
        width="86"
        height="54"
        rx="6"
        pathLength="46"
        stroke-dasharray="0 1"
        opacity="0.46"
      />
      <path
        d="M85 103A10 10 0 1 1 95 103L97 116H83Z"
        pathLength="16"
        stroke-dasharray="0 1"
      />
    {/if}
  </g>
</svg>

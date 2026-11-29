<script module lang="ts">
  export enum PictogramKind {
    Laptop = 'laptop',
    Cloud = 'cloud',
    Phone = 'phone',
  }

  // Each character is one dot pitch. The screen interiors leave room for the lock.
  const shapes = {
    [PictogramKind.Laptop]: [
      '..#################..',
      '..#...............#..',
      '..#...............#..',
      '..#...............#..',
      '..#...............#..',
      '..#...............#..',
      '..#...............#..',
      '..#...............#..',
      '..#...............#..',
      '..#...............#..',
      '..#################..',
      '.#.................#.',
      '#####################',
      '.###################.',
    ],
    [PictogramKind.Cloud]: [
      '........###......',
      '.......#...#.....',
      '......#.....#....',
      '...##.#.....#....',
      '..#..#......#.##.',
      '.#...........#..#',
      '.#..............#',
      '#...............#',
      '#...............#',
      '.#.............#.',
      '..#############..',
    ],
    [PictogramKind.Phone]: [
      '.#########.',
      '#.........#',
      '#...###...#',
      '#.........#',
      '#.........#',
      '#.........#',
      '#.........#',
      '#.........#',
      '#.........#',
      '#.........#',
      '#.........#',
      '#.........#',
      '#.........#',
      '#.........#',
      '#..#####..#',
      '#.........#',
      '.#########.',
    ],
  } as const
</script>

<script lang="ts">
  let { kind, label = '' }: { kind: PictogramKind; label?: string } = $props()
  const isDevice = $derived(kind !== PictogramKind.Cloud)
  const rows = $derived(shapes[kind])
  const columns = $derived(rows[0].length)
</script>

<svg
  width={`calc(var(--dot-pitch) * ${columns})`}
  viewBox={`0 0 ${columns} ${rows.length}`}
  fill="currentColor"
  {...isDevice ? { role: 'img', 'aria-label': label } : { 'aria-hidden': true }}
>
  {#each rows as row, y (y)}
    {#each row as cell, x (x)}
      {#if cell === '#'}<circle cx={x + 0.5} cy={y + 0.5} r=".38" />{/if}
    {/each}
  {/each}
  {#if isDevice}
    <g
      transform={`translate(${columns / 2} ${kind === PictogramKind.Laptop ? 5.5 : 8.5})`}
    >
      <path
        d="M-1.5 0v-1.25a1.5 1.5 0 0 1 3 0V0"
        fill="none"
        stroke="currentColor"
        stroke-width=".85"
      />
      <rect x="-2.3" y="-.45" width="4.6" height="3.5" rx=".5" />
    </g>
  {/if}
</svg>

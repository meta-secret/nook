import { ui } from '../../keyring-onboarding/setup/ui'

const focus =
  'focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[#8fa3c0]'

/** The setup sketch's blued-gunmetal tokens, extended for a phone shell.
 * The lead is brushed steel with the tanto cut; alternatives are boxed tone
 * plates one step smaller in height, type and icon. */
export const mobile = {
  eyebrow: ui.eyebrow,
  sub: ui.sub,
  mono: ui.mono,
  plate: ui.plate,
  title:
    'mt-1.5 text-[24px] leading-[1.15] font-semibold tracking-tight text-balance',
  lead: `${ui.primary} ${focus}`,
  danger: `flex h-12 w-full items-center justify-center gap-2 bg-[#9e4038] text-[15px] font-semibold text-[#fbeeec] transition [clip-path:polygon(0_0,calc(100%-14px)_0,100%_14px,100%_100%,0_100%)] hover:bg-[#ac473e] ${focus}`,
  alt: `inline-flex h-11 shrink-0 items-center justify-center gap-1.5 bg-[#1a1d20] px-3.5 text-[13px] font-medium text-[#b9bcc1] shadow-[inset_0_0_0_1px_#2c3035] transition hover:bg-[#1f2326] hover:text-[#e9e8e4] ${focus}`,
  back: `inline-flex h-11 shrink-0 items-center gap-1.5 border-[1.5px] border-dotted border-[#6b7178]! px-3 text-[13px] font-medium text-[#b9bcc1] transition hover:border-[#8fa3c0]! hover:text-[#e9e8e4] ${focus}`,
  icon: `relative grid size-11 shrink-0 place-items-center text-[#a4a8ae] transition hover:bg-[#181b1e] hover:text-[#e9e8e4] ${focus}`,
  row: `flex min-h-14 w-full items-center gap-3 bg-[#181b1e] px-4 py-2.5 text-left transition hover:bg-[#1d2124] ${focus}`,
  tile: 'grid size-10 shrink-0 place-items-center bg-[#23272b] text-[#c9ccd0]',
  section:
    'mb-2 mt-6 font-mono text-[11px] tracking-[0.18em] text-[#5d6268] uppercase',
  field:
    'block font-mono text-[11px] tracking-[0.14em] text-[#80858c] uppercase',
  input: `mt-1.5 h-12 w-full bg-[#16191c] px-3 text-[15px] text-[#e9e8e4] shadow-[inset_0_-2px_0_#2c3035] outline-none placeholder:text-[#4a5058] focus:shadow-[inset_0_-2px_0_#8fa3c0]`,
  /** A choice that shows its pick with a titanium inset edge. */
  choice: `flex min-h-11 items-center justify-center gap-1.5 bg-[#181b1e] px-3 text-[13px] font-medium transition hover:bg-[#1d2124] ${focus}`,
  picked: 'text-[#e9e8e4] shadow-[inset_0_0_0_1.5px_#8fa3c0]',
  unpicked: 'text-[#a4a8ae]',
  dock: 'shrink-0 bg-[#0f1113] px-5 pt-3 pb-[max(0.75rem,env(safe-area-inset-bottom))]',
} as const

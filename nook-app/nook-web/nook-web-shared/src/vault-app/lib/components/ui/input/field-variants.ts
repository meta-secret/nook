export class FieldVariants {
  private static readonly base =
    "flex w-full rounded-none border border-input bg-background px-3 text-sm focus:outline-hidden focus:border-foreground/40 focus:ring-2 focus:ring-ring";

  static readonly input = {
    default: `${FieldVariants.base} h-10`,
    credential: `${FieldVariants.base} h-11 font-mono sm:h-10 disabled:opacity-60 aria-invalid:border-destructive`,
    compact:
      "h-9 min-w-0 border border-border bg-card px-3 text-sm text-foreground outline-none focus-visible:border-foreground/50 focus-visible:ring-2 focus-visible:ring-ring",
    rounded:
      "w-full rounded-md border border-input bg-background px-3 py-2 text-sm outline-none focus:border-ring focus:ring-2 focus:ring-ring/30",
    setup: "device-setup-input",
    plain: "",
  };

  static readonly textarea = {
    default: `${FieldVariants.base} py-2`,
    code: "w-full rounded-md border border-border bg-background px-3 py-2 font-mono text-xs",
    plain: "",
  };
}

/** Shared with controls that must stay plain elements. */
import { tv, type VariantProps } from "tailwind-variants";

class ButtonStyles {
  static readonly variants = ButtonStyles.build();

  private static build() {
    const standardButtons = {
      default:
        "nk-steel bg-primary text-primary-foreground hover:bg-primary/90",
      destructive:
        "bg-destructive text-destructive-foreground hover:bg-destructive/90",
      outline:
        "border-input bg-background hover:bg-accent hover:text-accent-foreground border",
      secondary: "bg-secondary text-secondary-foreground hover:bg-secondary/80",
      ghost: "hover:bg-accent hover:text-accent-foreground",
      link: "text-primary underline-offset-4 hover:underline",
    };

    // These actions own their layout, including their focus and sizing rules.
    const actionButtons = {
      plain: "",
      "header-tool":
        "size-11 items-center justify-center rounded-[var(--button-radius-compact)] text-muted-foreground transition-colors hover:bg-accent hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring",
      "menu-action":
        "flex min-h-11 w-full items-center gap-2.5 rounded-[var(--button-radius)] px-3 py-2 text-left text-sm text-muted-foreground transition-colors hover:bg-accent hover:text-foreground disabled:pointer-events-none disabled:opacity-50",
      "text-action":
        "min-h-11 text-sm font-medium underline underline-offset-4 focus-visible:ring-2 focus-visible:ring-ring",
      "icon-action": "nk-icon-btn",
      setup: "device-setup-primary",
      "setup-secondary": "device-setup-secondary",
      "muted-link":
        "text-xs text-muted-foreground underline underline-offset-4 hover:text-foreground disabled:opacity-60",
      "vault-row": "nk-vault-row",
      choice:
        "nk-frame-nick nk-frame-interactive nk-choice-tile flex min-h-14 items-center gap-2.5 px-3 py-2.5 text-left focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-hidden",
      chip: "nk-chip",
      terminal:
        "rounded-[var(--button-radius-compact)] border px-4 py-2 text-xs",
      tile: "group rounded-[var(--button-radius)] border border-border bg-background p-4 text-left transition hover:shadow-md disabled:opacity-60",
      "card-row":
        "grid w-full grid-cols-[auto_1fr_auto] items-center gap-5 border border-l-2 px-5 py-5 text-left transition",
      "choice-path":
        "grid grid-cols-[auto_1fr_auto] items-center gap-3 nk-frame-nick nk-frame-interactive px-4 py-3 text-left text-foreground disabled:opacity-60",
    };

    type StandardVariant = keyof typeof standardButtons;
    const standard: StandardVariant[] = [
      "default",
      "destructive",
      "outline",
      "secondary",
      "ghost",
      "link",
    ];
    const sizes = {
      default: "",
      sm: "h-9 px-3",
      lg: "h-11 px-8",
      icon: "size-10",
    };
    type ButtonVariantConfig = {
      variants: {
        variant: typeof standardButtons & typeof actionButtons;
        size: typeof sizes;
      };
      compoundVariants: {
        variant: StandardVariant[];
        size?: keyof typeof sizes;
        class: string;
      }[];
      defaultVariants: { variant: "default"; size: "default" };
    };
    const buttonVariantConfig: ButtonVariantConfig = {
      variants: {
        variant: { ...standardButtons, ...actionButtons },
        size: sizes,
      },
      compoundVariants: [
        {
          variant: standard,
          class:
            "ring-offset-background focus-visible:ring-ring inline-flex items-center justify-center gap-2 whitespace-nowrap text-sm font-medium transition-colors focus-visible:ring-2 focus-visible:ring-offset-2 focus-visible:outline-hidden disabled:pointer-events-none disabled:opacity-50 [&_svg]:pointer-events-none [&_svg]:size-4 [&_svg]:shrink-0",
        },
        {
          variant: standard,
          size: "default",
          class: "h-10 rounded-[var(--button-radius)] px-4 py-2",
        },
        {
          variant: standard,
          size: "lg",
          class: "rounded-[var(--button-radius)]",
        },
        {
          variant: standard,
          size: "sm",
          class: "rounded-[var(--button-radius-compact)]",
        },
        {
          variant: standard,
          size: "icon",
          class: "rounded-[var(--button-radius-compact)]",
        },
      ],
      defaultVariants: { variant: "default", size: "default" },
    };
    return tv(buttonVariantConfig);
  }
}

export default ButtonStyles.variants;

export type ButtonVariant = VariantProps<
  typeof ButtonStyles.variants
>["variant"];
export type ButtonSize = VariantProps<typeof ButtonStyles.variants>["size"];

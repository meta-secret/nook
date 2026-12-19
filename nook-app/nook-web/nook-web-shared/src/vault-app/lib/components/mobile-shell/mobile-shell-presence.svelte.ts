import { getContext, hasContext, setContext } from "svelte";
import type { Attachment } from "svelte/attachments";
import { SvelteSet } from "svelte/reactivity";
import { ColorMode } from "$lib/app/theme";

/** The page surface's colour mode and its switch, which the phone shell's
 * More tab offers in place of the app header. */
export type MobileShellTheme = {
  readonly colorMode: () => ColorMode;
  readonly toggle: () => void;
};

/**
 * Whether the phone shell is on screen. The shell has its own header, tab
 * bar and toasts, so the page surface leaves out the app header, the site
 * footer and its own padding while one is mounted.
 */
export class MobileShellPresence {
  private readonly shells = new SvelteSet<HTMLElement>();

  constructor(readonly theme: MobileShellTheme) {}

  static install(theme: MobileShellTheme): MobileShellPresence {
    return setContext(MobileShellPresence, new MobileShellPresence(theme));
  }

  static current(): MobileShellPresence | false {
    if (!hasContext(MobileShellPresence)) return false;
    return getContext<MobileShellPresence>(MobileShellPresence);
  }

  get shown(): boolean {
    return this.shells.size > 0;
  }

  readonly attach: Attachment<HTMLElement> = (element) => {
    this.shells.add(element);
    return () => {
      this.shells.delete(element);
    };
  };
}

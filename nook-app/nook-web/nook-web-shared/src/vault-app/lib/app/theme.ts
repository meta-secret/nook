export enum ColorMode {
  Light = "light",
  Dark = "dark",
}

const THEME_STORAGE_KEY = "nook_color_mode";

type InitialColorMode = {
  readonly mode: ColorMode;
  readonly followsSystem: boolean;
};

class BrowserColorMode {
  constructor(private readonly browser: typeof globalThis) {}

  initial(): InitialColorMode {
    try {
      const stored = this.browser.localStorage.getItem(THEME_STORAGE_KEY);
      if (stored === "system") {
        const dark = this.browser.matchMedia(
          "(prefers-color-scheme: dark)",
        ).matches;
        return {
          mode: dark ? ColorMode.Dark : ColorMode.Light,
          followsSystem: true,
        };
      }
      if (stored === ColorMode.Light) {
        return { mode: ColorMode.Light, followsSystem: false };
      }
    } catch {
      // The default is also available when an origin cannot read storage.
    }
    return { mode: ColorMode.Dark, followsSystem: false };
  }

  manualColorMode(current: ColorMode): ColorMode {
    const selected =
      current === ColorMode.Dark ? ColorMode.Light : ColorMode.Dark;
    try {
      this.browser.localStorage.setItem(THEME_STORAGE_KEY, selected);
    } catch {
      // The visible choice remains available for this visit.
    }
    return selected;
  }
}

export const browserColorMode = new BrowserColorMode(globalThis);

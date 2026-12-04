// Match the workspace's md breakpoint, including narrow desktop windows.
export const COMPACT_VIEWPORT = "(width < 48rem)";

type BrowserExtensionEnvironment = {
  maxTouchPoints: number;
  platform: string;
  userAgent: string;
  userAgentData?: { mobile?: boolean; platform?: string };
};

export type ExtensionInstallContext = {
  readonly environment: BrowserExtensionEnvironment;
  readonly compact: boolean;
};

/** Filter new installations without suppressing access to an installed extension. */
export function canOfferExtensionInstallation({
  environment,
  compact,
}: ExtensionInstallContext): boolean {
  if (compact) return false;
  if (environment.userAgentData?.mobile) return false;
  const platform = environment.userAgentData?.platform;
  if (platform && /^(Android|iOS|iPadOS)$/i.test(platform)) return false;
  if (
    /Android|webOS|iPhone|iPad|iPod|BlackBerry|IEMobile|Opera Mini|Mobi|Tablet|Kindle|Silk\//i.test(
      environment.userAgent,
    )
  ) {
    return false;
  }

  // iPadOS can request desktop pages with a macOS user agent.
  const isDesktopModeIPad =
    environment.platform === "MacIntel" && environment.maxTouchPoints > 1;
  return !isDesktopModeIPad;
}

/** Keep the separate failure screenshot and the interactive trace without
 * continuously sampling a second stream of images on the native Edge runner. */
export const windowsFailureTrace = {
  mode: "retain-on-failure",
  screenshots: false,
  snapshots: true,
  sources: true,
} as const;

import workspaceTheme from '../../../nook-web-shared/src/workspace-theme.css' with { type: 'text' }

/** The Pilot's host element. Other in-page Nook surfaces share its corner. */
export const WIDGET_HOST_ID = 'nook-auth-widget'

/** Extension-owned shadow roots use the same palette as our extension pages. */
export const IN_PAGE_SURFACE_THEME = `
    ${workspaceTheme}
    :host {
      color-scheme: dark;
      --nk-bg: var(--workspace-canvas);
      --nk-card: var(--workspace-sidebar);
      --nk-raised: var(--workspace-selected);
      --nk-fg: var(--workspace-ink);
      --nk-muted: var(--workspace-secondary);
      --nk-primary: var(--workspace-ink);
      --nk-primary-fg: var(--workspace-canvas);
      --nk-success: var(--workspace-success);
      --nk-warning: var(--workspace-warning);
      --nk-mono: var(--workspace-code-font);
    }
    :host :is(button, input:not([type='radio'])):focus-visible {
      outline: none;
      background: var(--workspace-focus-fill);
      color: var(--workspace-focus-ink);
      forced-color-adjust: none;
    }
`

/**
 * Where an in-page surface mounts. A native modal dialog (`showModal()`)
 * renders in the browser's top layer and makes everything outside it inert,
 * so a surface under the root element would sit beneath the dialog and take
 * no clicks. While one is open, the surface mounts inside the topmost modal
 * dialog; its fixed position still follows the viewport.
 */
class InPageSurfaceMount {
  constructor(private readonly browser: typeof globalThis) {}

  parent(): Element {
    const modals = Array.from(
      this.browser.document.querySelectorAll('dialog'),
    ).filter((dialog) => dialog.matches(':modal'))
    const [topmost = this.browser.document.documentElement] = modals.slice(-1)
    return topmost
  }
}

export const inPageSurfaceMount = new InPageSurfaceMount(globalThis)

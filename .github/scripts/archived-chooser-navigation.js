// Published SPAs intercept even same-origin chooser links with pushState.
// Keep native link activation when an old build points at its private chooser.
const mountedChooser = new URL('releases/', import.meta.url).pathname;

document.addEventListener(
  'click',
  (event) => {
    if (event.defaultPrevented || !(event.target instanceof Element)) return;
    const link = event.target.closest('a[href]');
    if (!(link instanceof HTMLAnchorElement) || link.origin !== location.origin)
      return;
    if (link.pathname === mountedChooser) link.pathname = '/releases/';
    else if (link.pathname === mountedChooser + 'ru')
      link.pathname = '/releases/ru';
    else return;
    event.stopPropagation();
  },
  true,
);

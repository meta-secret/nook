// Apply the public site's remembered appearance before the first paint.
;(() => {
  let theme = matchMedia('(prefers-color-scheme: dark)').matches
    ? 'dark'
    : 'light'
  try {
    const saved = localStorage.getItem('nook_color_mode')
    if (saved === 'light' || saved === 'dark') theme = saved
  } catch {
    // System appearance is still available when browser storage is disabled.
  }
  document.documentElement.dataset.theme = theme
})()

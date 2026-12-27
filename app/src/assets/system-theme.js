// Runs before the first paint. A separate file, because the app's CSP forbids inline scripts.
document.documentElement.setAttribute(
  'data-theme',
  window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light',
);

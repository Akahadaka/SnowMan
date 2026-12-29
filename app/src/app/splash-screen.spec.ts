import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import tailwindConfig from '../../tailwind.config.js';
import tauriConfig from '../../src-tauri/tauri.conf.json';
import rustSource from '../../src-tauri/src/lib.rs?raw';
import indexHtml from '../index.html?raw';

// Vitest replaces imported style sheets with an empty text, even with `?raw`.
const styles = readFileSync(new URL('../styles.css', import.meta.url), 'utf8');

const themes: Record<string, Record<string, string>> = Object.assign(
  {},
  ...tailwindConfig.daisyui.themes,
);

describe('splash screen', () => {
  it('is part of the page itself, beside the element that Angular empties', () => {
    expect(indexHtml).toMatch(/<app-root><\/app-root>\s*(<!--.*-->\s*)?<div\s+id="splash"/);
    expect(indexHtml).toContain('src="assets/snowman-logo.svg"');
    expect(indexHtml).toContain('class="splash-snowflake');
  });

  it('stands still for people who want less motion', () => {
    expect(styles).toMatch(/prefers-reduced-motion: reduce\)\s*{\s*\.splash-snowflake/);
  });

  it('leaves creating the window to the code that knows its colour', () => {
    expect(tauriConfig.app.windows[0]).toMatchObject({ create: false });
  });

  it('gives the window the background of the themes', () => {
    expect(themes['dark']['base-100']).toBe('#1d232a');
    expect(rustSource).toContain('DARK_BACKGROUND: Color = Color(0x1d, 0x23, 0x2a, 0xff)');
    expect(themes['light']['base-100']).toBe('oklch(100% 0 0)');
    expect(rustSource).toContain('LIGHT_BACKGROUND: Color = Color(0xff, 0xff, 0xff, 0xff)');
  });
});

// Builds the site with a made-up Google tag id and checks the cookie choice in a real browser. This file plays Google:
// the browser cannot reach any server. Needs Edge or Chrome, and playwright-core, which the website does not depend on.
// Set PLAYWRIGHT_CORE to the path of its index.mjs if Node does not find it. Without it, the tests are skipped.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { extname, join } from 'node:path';
import { after, afterEach, before, beforeEach, describe, it } from 'node:test';
import { pathToFileURL } from 'node:url';
import { SITE_URL } from '../src/site-details.mjs';

const website = join(import.meta.dirname, '..');
const TAG_ID = 'G-TEST000000';
const TYPES = {
  '.html': 'text/html',
  '.js': 'text/javascript',
  '.css': 'text/css',
  '.svg': 'image/svg+xml',
};

// Like Google's tag where it matters: it sets its cookies and sends once at the start and once more when the page goes
// away, and does neither after it was disabled in the way that Google documents.
const FAKE_TAG = `
  const report = () => {
    if (window['ga-disable-${TAG_ID}']) return;
    for (const name of ['_ga', '_ga_TEST000000']) {
      document.cookie = name + '=1; path=/; max-age=1000; domain=' + location.hostname;
    }
    navigator.sendBeacon('https://region1.google-analytics.com/g/collect');
  };
  report();
  addEventListener('pagehide', report);
`;

async function launchBrowser() {
  const path = process.env.PLAYWRIGHT_CORE;
  const playwright = await import(path ? pathToFileURL(path).href : 'playwright-core').catch(
    (error) => {
      if (path) throw error;
    },
  );
  if (!playwright) return undefined;
  const args = [
    '--host-resolver-rules=MAP * ~NOTFOUND',
    // The banner is not shown to automated browsers.
    '--disable-blink-features=AutomationControlled',
  ];
  for (const channel of ['chrome', 'msedge']) {
    const browser = await playwright.chromium.launch({ channel, args }).catch(() => undefined);
    if (browser) return browser;
  }
  return undefined;
}

function luminance(color) {
  const [red, green, blue] = color.match(/[\d.]+/g).map((part) => {
    const share = Number(part) / 255;
    return share <= 0.04045 ? share / 12.92 : ((share + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * red + 0.7152 * green + 0.0722 * blue;
}

function contrast(one, other) {
  const [dark, light] = [luminance(one), luminance(other)].sort((a, b) => a - b);
  return (light + 0.05) / (dark + 0.05);
}

const looksOf = (locator) =>
  locator.evaluate((element) => {
    const { backgroundColor, color, borderColor, fontSize, fontWeight } = getComputedStyle(element);
    const { width, height } = element.getBoundingClientRect();
    return { backgroundColor, color, borderColor, fontSize, fontWeight, width, height };
  });

const browser = await launchBrowser();
const skip = browser ? false : 'playwright-core or a browser is missing';

describe('the cookie choice', { skip }, () => {
  let site;
  let context;
  let page;
  let foreign;

  const banner = () => page.locator('#cc-main .cm');
  const button = (name) => banner().getByRole('button', { name, exact: true });
  const isTag = (address) => address.startsWith('https://www.googletagmanager.com/');
  const analyticsCookies = async () =>
    (await context.cookies()).map(({ name }) => name).filter((name) => name.startsWith('_ga'));

  /** Long enough for a request that should not be there. */
  const settle = () => page.waitForTimeout(700);

  const open = async (path) => {
    await page.goto(`${SITE_URL}${path}`);
    await settle();
  };

  const answer = async (name) => {
    await button(name).click();
    await settle();
  };

  const assertNothingOfGoogle = async () => {
    assert.deepEqual(foreign, []);
    assert.deepEqual(await analyticsCookies(), []);
  };

  before(() => {
    site = mkdtempSync(join(tmpdir(), 'snowman-website-'));
    execFileSync(
      process.execPath,
      ['node_modules/astro/bin/astro.mjs', 'build', '--outDir', site],
      { cwd: website, env: { ...process.env, TEST_GOOGLE_TAG_ID: TAG_ID } },
    );
  });

  after(async () => {
    await browser.close();
    rmSync(site, { recursive: true, force: true });
  });

  beforeEach(async () => {
    foreign = [];
    context = await browser.newContext({ colorScheme: 'light' });
    await context.route('**/*', (route) => {
      const url = new URL(route.request().url());
      if (url.origin === SITE_URL) {
        const file = join(site, url.pathname, url.pathname.endsWith('/') ? 'index.html' : '');
        if (!existsSync(file)) return route.fulfill({ status: 404 });
        const contentType = TYPES[extname(file)] ?? 'application/octet-stream';
        return route.fulfill({ body: readFileSync(file), contentType });
      }
      foreign.push(url.href);
      return isTag(url.href)
        ? route.fulfill({ body: FAKE_TAG, contentType: 'text/javascript' })
        : route.fulfill({ status: 204 });
    });
    page = await context.newPage();
    page.setDefaultTimeout(5000);
  });

  afterEach(() => context.close());

  it('asks nothing of Google before an answer', async () => {
    await open('/docs/');
    assert.ok(await banner().isVisible());
    await open('/privacy/');
    assert.ok(await banner().isVisible());
    await assertNothingOfGoogle();
  });

  it('asks nothing of Google after Reject, and does not ask again', async () => {
    await open('/docs/');
    await answer('Reject');
    await open('/privacy/');
    assert.ok(!(await banner().isVisible()));
    await assertNothingOfGoogle();
  });

  it('loads the tag after Accept, on this page and the next, without advertising', async () => {
    await open('/docs/');
    await answer('Accept');
    assert.equal(foreign[0], `https://www.googletagmanager.com/gtag/js?id=${TAG_ID}`);
    assert.deepEqual((await analyticsCookies()).sort(), ['_ga', '_ga_TEST000000']);
    const calls = await page.evaluate(() => window.dataLayer.map((entry) => [...entry]));
    assert.deepEqual(calls[0], [
      'consent',
      'default',
      {
        ad_storage: 'denied',
        ad_user_data: 'denied',
        ad_personalization: 'denied',
        analytics_storage: 'granted',
      },
    ]);
    assert.ok(calls.some(([command, id]) => command === 'config' && id === TAG_ID));

    foreign.length = 0;
    await open('/privacy/');
    assert.equal(foreign.filter(isTag).length, 1);
    assert.ok(!(await banner().isVisible()));
  });

  it('removes the cookies and stops after a later Reject', async () => {
    await open('/docs/');
    await answer('Accept');
    await page.getByRole('button', { name: 'Cookie settings' }).click();
    await settle();
    foreign.length = 0;
    const reloaded = page.waitForEvent('load');
    await button('Reject').click();
    await reloaded;
    await settle();
    await open('/privacy/');
    await assertNothingOfGoogle();
  });

  it('can be accepted later from the footer', async () => {
    await open('/docs/');
    await answer('Reject');
    await page.getByRole('button', { name: 'Cookie settings' }).click();
    await answer('Accept');
    assert.equal(foreign.filter(isTag).length, 1);
  });

  it('works with the keyboard', async () => {
    await open('/docs/');
    const reached = [];
    while (reached.length < 4 && reached.at(-1) !== 'Reject') {
      await page.keyboard.press('Tab');
      const focused = page.locator(':focus');
      reached.push(await focused.innerText());
      const outline = await focused.evaluate((element) => getComputedStyle(element).outlineStyle);
      assert.notEqual(outline, 'none', reached.at(-1));
    }
    assert.ok(reached.includes('Accept'));
    assert.equal(reached.at(-1), 'Reject');
    await page.keyboard.press('Enter');
    await settle();
    assert.ok(!(await banner().isVisible()));
    await assertNothingOfGoogle();
  });

  for (const colorScheme of ['light', 'dark']) {
    it(`has two equal, readable buttons in the ${colorScheme} theme`, async () => {
      await page.emulateMedia({ colorScheme });
      await open('/docs/');
      if (process.env.SCREENSHOTS) {
        await page.screenshot({ path: join(process.env.SCREENSHOTS, `banner-${colorScheme}.png`) });
      }
      const accept = await looksOf(button('Accept'));
      assert.deepEqual(await looksOf(button('Reject')), accept);
      assert.ok(contrast(accept.color, accept.backgroundColor) >= 4.5);

      const box = await looksOf(banner());
      const body = await looksOf(page.locator('body'));
      const text = await looksOf(page.locator('#cc-main .cm__desc'));
      assert.equal(luminance(box.backgroundColor) < 0.5, luminance(body.backgroundColor) < 0.5);
      assert.ok(contrast(text.color, box.backgroundColor) >= 4.5);
    });
  }
});

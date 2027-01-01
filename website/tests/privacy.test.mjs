// Checks what the site in dist/ says about privacy. Run `npm run build` first.
import assert from 'node:assert/strict';
import { existsSync, globSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { before, describe, it } from 'node:test';
import { parse } from 'node-html-parser';
import { GOOGLE_TAG_ID, PRIVACY_CONTACT, PRIVACY_NAME } from '../src/site-details.mjs';

const dist = join(import.meta.dirname, '../dist');
const read = (file) => readFileSync(join(dist, file), 'utf8');

describe('privacy', () => {
  it(
    'has a name and a contact address, because it uses Google Analytics',
    { skip: !GOOGLE_TAG_ID },
    () => {
      assert.ok(PRIVACY_NAME, 'PRIVACY_NAME is empty in src/site-details.mjs');
      assert.match(PRIVACY_CONTACT, /^\S+@\S+\.\S+$/, 'PRIVACY_CONTACT is no email address');
    },
  );

  it('uses no analytics cookies without an id, and says so', { skip: !!GOOGLE_TAG_ID }, () => {
    const traces = /googletagmanager|google-tag-id|cookie-?consent|cookie-choice|Cookie settings/i;
    const found = globSync('**/*.html', { cwd: dist }).filter((file) => traces.test(read(file)));
    assert.deepEqual(found, []);
    assert.match(read('privacy/index.html'), /uses no analytics cookies/);
  });

  it('is linked at the bottom of every page, with "Cookie settings" if there is an id', () => {
    for (const file of globSync('**/*.html', { cwd: dist })) {
      const footer = parse(read(file)).querySelector('.site-footer');
      assert.ok(footer?.querySelector('a[href="/privacy/"]'), file);
      assert.equal(/Cookie settings/.test(footer.text), !!GOOGLE_TAG_ID, file);
    }
  });

  describe('the page', () => {
    let page;
    let text;

    before(() => {
      assert.ok(existsSync(join(dist, 'privacy/index.html')), 'the privacy page is missing');
      page = parse(read('privacy/index.html')).querySelector('main');
      text = page.text.replace(/\s+/g, ' ');
    });

    it('shows who is responsible, or that this is missing', () => {
      assert.equal(/not filled in yet/.test(text), !(PRIVACY_NAME && PRIVACY_CONTACT));
      if (PRIVACY_NAME) assert.ok(text.includes(PRIVACY_NAME));
      if (PRIVACY_CONTACT) assert.ok(page.querySelector(`a[href="mailto:${PRIVACY_CONTACT}"]`));
    });

    it('has separate parts for the app and the website', () => {
      const parts = page.querySelectorAll('h2').map((heading) => heading.text.trim());
      for (const part of ['usage data', 'crash reports', 'online mods']) {
        assert.ok(parts.includes(`The app: ${part}`), part);
      }
      assert.ok(parts.includes('The website'));
    });

    it('says who receives crash reports and what they leave out', () => {
      const report = text.slice(text.indexOf('The app: crash reports'));
      for (const words of [
        'Sentry',
        'European Union',
        'IP address',
        'not hold the text of the error',
      ]) {
        assert.ok(report.includes(words), words);
      }
    });

    it('says where the list of mods comes from', () => {
      assert.match(text, /Google Cloud Storage/);
    });

    it('says how to remove the id after uninstalling', () => {
      assert.ok(text.includes('%APPDATA%\\com.akahadaka.snowman'));
      assert.match(text, /portable version/);
      assert.doesNotMatch(text, /\.msi/);
    });

    it('says what the cookie with the answer holds', { skip: !GOOGLE_TAG_ID }, () => {
      assert.match(text, /cc_cookie.*random number that the website does not use/);
    });

    it('says that switching on again also removes the old id', () => {
      const guide = parse(read('docs/usage-data/index.html')).querySelector('main').text;
      for (const words of [text, guide.replace(/\s+/g, ' ')]) {
        assert.match(words, /until you close SnowMan or switch usage data on again/);
      }
    });

    it('makes no promise that the design does not keep', () => {
      for (const name of ['privacy/index.html', 'docs/usage-data/index.html']) {
        const words = parse(read(name)).querySelector('main').text;
        assert.doesNotMatch(words, /anonym|complian|comply|GDPR|you agree/i, name);
      }
    });
  });
});

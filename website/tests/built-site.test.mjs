// Checks the site in dist/. Run `npm run build` first.
import assert from 'node:assert/strict';
import { existsSync, readFileSync, readdirSync, statSync } from 'node:fs';
import { extname, join, relative } from 'node:path';
import { before, describe, it } from 'node:test';
import { parse } from 'node-html-parser';
import { HAS_RELEASE, REPOSITORY_URL, SITE_URL } from '../src/site-details.mjs';

const website = join(import.meta.dirname, '..');
const dist = join(website, 'dist');
const KILOBYTE = 1024;

const read = (file) => readFileSync(join(dist, file), 'utf8');
const sizeOf = (file) => statSync(join(dist, file)).size;

const listFiles = (folder) =>
  readdirSync(folder, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile())
    .map((entry) => relative(folder, join(entry.parentPath, entry.name)).replaceAll('\\', '/'));

/** The file that Hosting serves for an address, or undefined. */
function fileFor(pathname) {
  const path = decodeURIComponent(pathname).slice(1);
  const file = path === '' || path.endsWith('/') ? `${path}index.html` : path;
  return existsSync(join(dist, file)) ? file : undefined;
}

/** Everything that an element refers to. */
function addressesOf(element) {
  const candidates = (element.getAttribute('srcset') ?? '').split(',');
  return [
    ...['href', 'src', 'poster'].map((name) => element.getAttribute(name)),
    ...candidates.map((candidate) => candidate.trim().split(/\s+/)[0]),
  ].filter(Boolean);
}

const isOwn = (url) => url.origin === new URL(SITE_URL).origin;

describe('the built site', () => {
  let files;
  let pages;

  before(() => {
    assert.ok(existsSync(dist), 'dist/ is missing: run `npm run build` first');
    files = listFiles(dist);
    pages = new Map(
      files.filter((file) => file.endsWith('.html')).map((file) => [file, parse(read(file))]),
    );
  });

  it('has a page for unknown addresses', () => {
    assert.ok(pages.has('404.html'));
  });

  it('has a robots.txt that names an existing sitemap', () => {
    const address = read('robots.txt').match(/^Sitemap: (.+)$/m)?.[1];
    assert.ok(address?.startsWith(SITE_URL));
    assert.ok(fileFor(new URL(address).pathname));
  });

  it('has no broken internal link, image or anchor', () => {
    const broken = [];
    for (const [file, root] of pages) {
      const base = new URL(file.replace(/index\.html$/, ''), `${SITE_URL}/`);
      for (const address of root.querySelectorAll('*').flatMap(addressesOf)) {
        const url = new URL(address, base);
        if (!isOwn(url)) continue;
        const target = fileFor(url.pathname);
        const anchor = decodeURIComponent(url.hash.slice(1));
        if (!target || (anchor && !pages.get(target)?.getElementById(anchor))) {
          broken.push(`${file}: ${address}`);
        }
      }
    }
    assert.deepEqual(broken, []);
  });

  it('loads nothing from other servers', () => {
    const loading = 'script, img, source, iframe, video, audio, embed, link';
    const onlyNames = new Set(['canonical', 'sitemap', 'alternate']);
    const foreign = [...pages].flatMap(([file, root]) =>
      root
        .querySelectorAll(loading)
        .filter((element) => !onlyNames.has(element.getAttribute('rel')))
        .flatMap(addressesOf)
        .filter((address) => !address.startsWith('data:') && !isOwn(new URL(address, SITE_URL)))
        .map((address) => `${file}: ${address}`),
    );
    const styles = files
      .filter((file) => file.endsWith('.css'))
      .filter((file) => /(url\(|@import)\s*["']?(https?:)?\/\//.test(read(file)));
    assert.deepEqual([...foreign, ...styles], []);
  });

  it('describes every page for search engines', () => {
    for (const [file, root] of pages) {
      assert.equal(root.querySelectorAll('h1').length, 1, `${file}: one h1`);
      assert.ok(root.querySelector('title')?.text.trim(), `${file}: title`);
      if (file === '404.html') continue;
      const description = root.querySelector('meta[name="description"]')?.getAttribute('content');
      assert.ok(description, `${file}: description`);
      assert.equal(
        root.querySelector('link[rel="canonical"]')?.getAttribute('href'),
        `${SITE_URL}/${file.replace(/index\.html$/, '')}`,
        `${file}: canonical`,
      );
    }
  });

  it('has the picture that other sites show with a link', () => {
    for (const [file, root] of pages) {
      const address = root.querySelector('meta[property="og:image"]')?.getAttribute('content');
      assert.ok(address && fileFor(new URL(address).pathname), file);
    }
  });

  it('gives every image a text or marks it as decoration', () => {
    for (const [file, root] of pages) {
      const without = root.querySelectorAll('img').filter((image) => !image.hasAttribute('alt'));
      assert.deepEqual(without.map(String), [], file);
    }
  });

  it('holds no large file, and nothing that Firebase refuses without billing', () => {
    const refused = ['.exe', '.dll', '.bat', '.apk', '.ipa'];
    assert.deepEqual(
      files.filter((file) => sizeOf(file) > 300 * KILOBYTE || refused.includes(extname(file))),
      [],
    );
  });

  it('is the only copy of the user guide', () => {
    assert.ok(fileFor('/docs/getting-started/'));
    assert.ok(!existsSync(join(website, '../docs/external')));
  });

  describe('the landing page', () => {
    let root;

    before(() => {
      root = pages.get('index.html');
    });

    it('weighs under 500 KB, even with every image in every size', () => {
      const parts = new Set(
        root
          .querySelectorAll('script, img, source, link')
          .filter((element) => element.getAttribute('rel') !== 'sitemap')
          .flatMap(addressesOf)
          .filter((address) => !address.startsWith('data:'))
          .map((address) => fileFor(new URL(address, SITE_URL).pathname)),
      );
      const weight = [...parts.add('index.html')].reduce((sum, file) => sum + sizeOf(file), 0);
      assert.ok(weight < 500 * KILOBYTE, `${Math.round(weight / KILOBYTE)} KB`);
    });

    it('links to the download, the docs and GitHub', () => {
      const links = new Set(root.querySelectorAll('a').map((link) => link.getAttribute('href')));
      const expected = [
        `${REPOSITORY_URL}/releases/latest`,
        REPOSITORY_URL,
        '/docs/',
        '/docs/how-the-game-stays-safe/',
      ];
      assert.deepEqual(
        expected.filter((address) => !links.has(address)),
        [],
      );
    });

    it('says so while there is no release to download', () => {
      assert.equal(/first release/i.test(root.querySelector('main')?.text ?? ''), !HAS_RELEASE);
    });

    it('says that SnowMan is unofficial', () => {
      assert.match(root.querySelector('body').text, /not affiliated/);
    });
  });
});

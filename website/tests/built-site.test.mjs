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
  return statSync(join(dist, file), { throwIfNoEntry: false })?.isFile() ? file : undefined;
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
      // Starlight gives the 404 page an address of its own, which nobody is sent to.
      if (file === '404.html') root.querySelector('link[rel="canonical"]')?.remove();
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
      .filter((file) => /\.(css|html)$/.test(file))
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

    for (const theme of ['light', 'dark']) {
      it(`weighs under 500 KB in the ${theme} theme`, () => {
        const other = theme === 'light' ? 'dark' : 'light';
        const parts = new Set(['index.html']);
        for (const element of root.querySelectorAll('script, img, source, link')) {
          const isOther = element.parentNode.getAttribute?.('data-picture-theme') === other;
          // Small screens load the narrow pictures instead of the wide ones, which weigh more.
          if (isOther || element.rawTagName === 'source') continue;
          if (['canonical', 'sitemap'].includes(element.getAttribute('rel'))) continue;
          for (const address of addressesOf(element)) {
            if (!address.startsWith('data:')) {
              parts.add(fileFor(new URL(address, SITE_URL).pathname));
            }
          }
        }
        // Everything that the style sheets refer to, such as fonts.
        for (const sheet of [...parts].filter((file) => file.endsWith('.css'))) {
          for (const [, address] of read(sheet).matchAll(/url\(["']?(\/[^"')]+)/g)) {
            parts.add(fileFor(address));
          }
        }
        assert.ok([...parts].some((file) => file.endsWith('.woff2')) && parts.size > 5);
        const weight = [...parts].reduce((sum, file) => sum + sizeOf(file), 0);
        assert.ok(weight < 500 * KILOBYTE, `${Math.round(weight / KILOBYTE)} KB`);
      });
    }

    it('keeps the spaces around bold words and links', () => {
      // Astro drops a line break beside an element unless the source says {' '}.
      const glued = root
        .querySelector('main')
        .innerHTML.match(/[\w.,;:](?=<(?:a|b)[ >])|<\/(?:a|b)>(?=\w)/g);
      assert.equal(glued, null);
    });

    it('links to the download, the docs and GitHub', () => {
      const links = new Set(root.querySelectorAll('a').map((link) => link.getAttribute('href')));
      const expected = [
        `${REPOSITORY_URL}/releases/latest`,
        REPOSITORY_URL,
        '/docs/',
        '/docs/how-the-game-stays-safe/',
        '/profiles/',
      ];
      assert.deepEqual(
        expected.filter((address) => !links.has(address)),
        [],
      );
    });

    it('says so while there is no release to download', () => {
      assert.equal(/first release/i.test(root.querySelector('main')?.text ?? ''), !HAS_RELEASE);
    });

    it('does not ask for a key, because browsing needs none', () => {
      assert.doesNotMatch(root.querySelector('main').text, /API key/i);
    });

    it('names the licence', () => {
      assert.match(root.querySelector('main').text, /GPL-3\.0/);
    });

    it('says that SnowMan is unofficial', () => {
      assert.match(root.querySelector('body').text, /not affiliated/);
    });
  });
});

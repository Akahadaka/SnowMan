// Checks the page with ready-made profiles in dist/. Run `npm run build` first.
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { before, describe, it } from 'node:test';
import { inflateRawSync } from 'node:zlib';
import { parse } from 'node-html-parser';

const dist = join(import.meta.dirname, '..', 'dist');

/** Reads a profile as SnowMan does. */
function readProfile(file) {
  const [format, packed] = readFileSync(join(dist, 'profiles', file), 'utf8')
    .trim()
    .split(':');
  assert.equal(format, 'SNOWMAN1', file);
  return JSON.parse(inflateRawSync(Buffer.from(packed, 'base64url')).toString());
}

describe('the page with ready-made profiles', () => {
  let files;
  let main;

  before(() => {
    files = readdirSync(join(dist, 'profiles')).filter((file) => file.endsWith('.snowman'));
    main = parse(readFileSync(join(dist, 'profiles', 'index.html'), 'utf8')).querySelector('main');
  });

  it('offers every profile for download', () => {
    const links = main.querySelectorAll('a[download]').map((link) => link.getAttribute('href'));
    assert.equal(files.length, 6);
    assert.deepEqual(links.sort(), files.map((file) => `/profiles/${file}`).sort());
  });

  it('lists exactly the mods in each file, with a link and the author', () => {
    for (const file of files) {
      const { name, mods } = readProfile(file);
      const list = main.querySelector(`[data-profile="${file}"]`);
      const rows = list.querySelectorAll('li');
      assert.equal(rows.length, mods.length, name);
      for (const [index, mod] of mods.entries()) {
        const link = rows[index].querySelector('a');
        assert.equal(link.textContent.trim(), mod.name);
        assert.match(link.getAttribute('href'), /^https:\/\/mod\.io\/g\/snowrunner\/m\/[\w-]+$/);
        assert.match(rows[index].textContent, /by \S+/, mod.name);
      }
    }
  });

  it('can be updated by a newer version of the same file', () => {
    for (const file of files) {
      const profile = readProfile(file);
      // Whoever has imported one keeps its id, so it must never change.
      assert.equal(profile.share_id, `snowman-${file.replace('.snowman', '')}`);
      const times = [profile.shared_at, ...(profile.history ?? [])];
      for (const time of times) {
        assert.match(time, /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$/, file);
        // SnowMan takes a time in the future for now, and then the next version would look old.
        assert.ok(Date.parse(time) <= Date.now(), file);
      }
      assert.deepEqual(times, [...new Set(times)].sort().reverse(), `${file}: the newest first`);
    }
  });

  it('marks the mods with program code', () => {
    const count = (file) => main.querySelectorAll(`[data-profile="${file}"] li .code`).length;
    assert.equal(count('next-gen-driver.snowman'), 5);
    assert.equal(count('real-life-trucking.snowman'), 1);
    assert.equal(count('long-haul.snowman'), 1);
    assert.equal(count('welcome-back.snowman'), 0);
  });

  it('says that nobody has played them through yet', () => {
    assert.match(main.textContent, /not been played/);
  });
});

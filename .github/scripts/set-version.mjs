// Gives SnowMan a version in every file that names one: node .github/scripts/set-version.mjs 0.3.0
// Without a version it prints the current one.
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const app = join(import.meta.dirname, '..', '..', 'app');
const JSON_VERSION = /("version": ")[^"]+/;

/** Each pattern keeps its first group and replaces the version after it. */
const PLACES = [
  ['src-tauri/tauri.conf.json', JSON_VERSION],
  ['src-tauri/Cargo.toml', /(^version = ")[^"]+/m],
  ['src-tauri/Cargo.lock', /(name = "snowman"\r?\nversion = ")[^"]+/],
  ['package.json', JSON_VERSION],
  ['package-lock.json', JSON_VERSION],
  // The file names the app a second time, as one of its packages.
  ['package-lock.json', /("": \{\s*"name": "app",\s*"version": ")[^"]+/],
];

const version = process.argv[2];
if (version === undefined) {
  console.log(JSON.parse(readFileSync(join(app, 'src-tauri/tauri.conf.json'), 'utf8')).version);
} else {
  if (!/^\d+\.\d+\.\d+$/.test(version)) throw new Error(`"${version}" is not a version like 0.3.0`);
  for (const [file, pattern] of PLACES) {
    const path = join(app, file);
    const text = readFileSync(path, 'utf8');
    if (!pattern.test(text)) throw new Error(`${file} has no version where it was expected`);
    writeFileSync(path, text.replace(pattern, (_, before) => before + version));
  }
}

import { expect, it } from 'vitest';
import { guessStore } from './store-guess';

it.each([
  ['D:\\SteamLibrary\\steamapps\\common\\SnowRunner', 'steam'],
  ['C:\\Program Files\\Epic Games\\SnowRunner', 'epic'],
  ['D:\\Games\\SnowRunner', 'other'],
])('guesses the store of %s as %s', (path, store) => {
  expect(guessStore(path)).toBe(store);
});

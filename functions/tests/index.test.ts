import { expect, test } from 'vitest';
import * as deployed from '../src/index.js';

/** A function that is exported by accident would be deployed. Add the name of a new one here. */
const FUNCTIONS: string[] = ['publishCatalogue', 'usage'];

test('deploys exactly the functions that are meant to be', () => {
  expect(Object.keys(deployed).sort()).toEqual([...FUNCTIONS].sort());
});

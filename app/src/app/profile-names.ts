/** Suggests an unused name for a copy: "Default (2)", then "Default (3)" and so on. */
export function suggestCopyName(name: string, existingNames: readonly string[]): string {
  const stem = name.replace(/ \(\d+\)$/, '');
  const taken = new Set(existingNames.map((existing) => existing.toLocaleLowerCase('en-GB')));

  let number = 2;
  while (taken.has(`${stem} (${number})`.toLocaleLowerCase('en-GB'))) {
    number++;
  }
  return `${stem} (${number})`;
}

/** A file name for a shared profile, without the characters that Windows refuses. */
export function profileFileName(name: string): string {
  const stem = name
    .replace(/[<>:"/\\|?*\p{Cc}]/gu, ' ')
    .replace(/\s+/g, ' ')
    .replace(/[. ]+$/, '')
    .trim();
  return `${stem || 'profile'}.snowman`;
}

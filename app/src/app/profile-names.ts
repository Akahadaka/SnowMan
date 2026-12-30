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

/** The name itself, or that of a copy if a profile has it already. */
export function suggestUnusedName(name: string, existingNames: readonly string[]): string {
  return existingNames.includes(name) ? suggestCopyName(name, existingNames) : name;
}

/**
 * A file name for a shared profile, without the characters that Windows refuses. The day, in a form
 * that sorts, shows everybody which file is the latest.
 */
export function profileFileName(name: string, sharedOn = new Date()): string {
  const stem = name
    .replace(/[<>:"/\\|?*\p{Cc}]/gu, ' ')
    .replace(/\s+/g, ' ')
    .replace(/[. ]+$/, '')
    .trim();
  const year = String(sharedOn.getFullYear());
  const month = String(sharedOn.getMonth() + 1).padStart(2, '0');
  const day = String(sharedOn.getDate()).padStart(2, '0');
  return `${stem || 'profile'} ${year}-${month}-${day}.snowman`;
}

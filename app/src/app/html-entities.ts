const NAMED_ENTITIES: ReadonlyMap<string, string> = new Map([
  ['amp', '&'],
  ['lt', '<'],
  ['gt', '>'],
  ['quot', '"'],
  ['apos', "'"],
  ['nbsp', ' '],
  ['ndash', '–'],
  ['mdash', '—'],
  ['hellip', '…'],
  ['lsquo', '‘'],
  ['rsquo', '’'],
  ['ldquo', '“'],
  ['rdquo', '”'],
  ['bull', '•'],
  ['middot', '·'],
  ['deg', '°'],
  ['copy', '©'],
  ['reg', '®'],
  ['trade', '™'],
]);

const ENTITY_PATTERN = /&(?:#(\d{1,7})|#[xX]([0-9a-fA-F]{1,6})|([a-zA-Z]{2,8}));/g;
const MAX_CODE_POINT = 0x10ffff;

/**
 * Decodes the common HTML entities in text written by mod authors.
 *
 * The result is plain text for interpolation only: decoded `<` and `>` are inert there, and must
 * never be handed to `innerHTML`. Each entity is decoded once, so `&amp;lt;` becomes `&lt;`.
 */
export function decodeHtmlEntities(text: string): string {
  return text.replace(
    ENTITY_PATTERN,
    (match: string, decimal?: string, hex?: string, name?: string) => {
      if (name) {
        return NAMED_ENTITIES.get(name) ?? match;
      }

      const codePoint = decimal ? parseInt(decimal, 10) : parseInt(hex ?? '', 16);
      return isPrintable(codePoint) ? String.fromCodePoint(codePoint) : match;
    },
  );
}

function isPrintable(codePoint: number): boolean {
  const isControl = codePoint < 32 && codePoint !== 9 && codePoint !== 10;
  const isSurrogate = codePoint >= 0xd800 && codePoint <= 0xdfff;
  return !isControl && !isSurrogate && codePoint <= MAX_CODE_POINT;
}

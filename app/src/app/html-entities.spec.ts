import { describe, expect, it } from 'vitest';
import { decodeHtmlEntities } from './html-entities';

describe('decodeHtmlEntities', () => {
  it('decodes named, decimal and hexadecimal entities', () => {
    expect(decodeHtmlEntities('Mud &amp; Snow &#39;25 &#x2013; &quot;Pro&quot;')).toBe(
      'Mud & Snow \'25 – "Pro"',
    );
  });

  it('decodes only once', () => {
    expect(decodeHtmlEntities('&amp;lt;b&amp;gt;')).toBe('&lt;b&gt;');
  });

  it('leaves unknown, invalid and bare ampersands alone', () => {
    const text = 'R&D &bogus; &#0; &#xD800; &#9999999; AT&T &valueOf;';
    expect(decodeHtmlEntities(text)).toBe(text);
  });
});

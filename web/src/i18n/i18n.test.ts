import { describe, expect, it } from 'vitest';
import { de } from './de';
import { en } from './en';

describe('dictionaries', () => {
  it('have the same keys and placeholders', () => {
    expect(Object.keys(en).sort()).toEqual(Object.keys(de).sort());
    const ph = (s: string) => (s.match(/\{\w+\}/g) ?? []).sort();
    for (const k of Object.keys(de) as (keyof typeof de)[]) {
      expect(ph(en[k]), k).toEqual(ph(de[k]));
    }
  });
});

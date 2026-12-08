import { describe, expect, it } from 'vitest';
import { fuzzyFilter, fuzzyScore } from './fuzzy';

describe('fuzzy tag matching', () => {
  const tags = ['holz', 'holzkiste', 'sperrholz', 'acryl', 'material:sperrholz', 'weihnachten'];
  it('ranks prefix before substring before typo', () => {
    expect(fuzzyFilter('holz', tags, (t) => t)).toEqual([
      'holz',
      'holzkiste',
      // equal substring score → alphabetical
      'material:sperrholz',
      'sperrholz',
    ]);
  });
  it('tolerates typos and diacritics', () => {
    expect(fuzzyScore('acryll', 'acryl')).not.toBeNull();
    expect(fuzzyScore('weihnachtn', 'weihnachten')).not.toBeNull();
    expect(fuzzyScore('Weihnächten', 'weihnachten')).toBe(0);
    expect(fuzzyScore('xyz', 'acryl')).toBeNull();
  });
});

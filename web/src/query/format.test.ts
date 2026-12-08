import { describe, expect, it } from 'vitest';
import {
  clearFilters,
  cycleTag,
  cycleValue,
  emptyQuery,
  formatQuery,
  hasFilters,
  setTagMode,
  tagMode,
  toggleExclude,
  toggleInclude,
  toggleTagExclude,
  toggleTagInclude,
  toggleTagMode,
} from './format';

describe('formatQuery', () => {
  it('matches the server format', () => {
    const q = {
      ...emptyQuery(),
      text: ['fuchs'],
      categories: ['vector', 'image'],
      tags: [['holz'], ['a', 'b c']],
      not_tags: ['test'],
      favorite: true,
      missing: false,
    };
    // Same expectation as the Rust unit test in search/query.rs.
    expect(formatQuery(q, 'de')).toBe(
      'kat:vector kat:image tag:holz tag:a,"b c" -tag:test fav:ja -status:fehlend fuchs',
    );
    expect(formatQuery(q, 'en')).toBe(
      'cat:vector cat:image tag:holz tag:a,"b c" -tag:test fav:yes -status:missing fuchs',
    );
  });

  it('quotes values with spaces', () => {
    const q = {
      ...emptyQuery(),
      collections: ['Weihnachten 2024'],
      folders: ['Weihnachten/Sterne'],
      text: ['roter fuchs'],
    };
    expect(formatQuery(q, 'de')).toBe(
      'col:"Weihnachten 2024" ordner:Weihnachten/Sterne "roter fuchs"',
    );
  });
});

describe('facet toggles', () => {
  it('cycles include → exclude → off', () => {
    let q = emptyQuery();
    q = cycleValue(q, 'categories', 'not_categories', 'cad');
    expect(q.categories).toEqual(['cad']);
    q = cycleValue(q, 'categories', 'not_categories', 'cad');
    expect(q.categories).toEqual([]);
    expect(q.not_categories).toEqual(['cad']);
    q = cycleValue(q, 'categories', 'not_categories', 'cad');
    expect(q.not_categories).toEqual([]);
  });

  it('cycles tags and switches AND/OR', () => {
    let q = cycleTag(cycleTag(emptyQuery(), 'holz'), 'acryl');
    expect(q.tags).toEqual([['holz'], ['acryl']]);
    q = toggleTagMode(q);
    expect(q.tags).toEqual([['holz', 'acryl']]);
    q = cycleTag(q, 'holz');
    expect(q.tags).toEqual([['acryl']]);
    expect(q.not_tags).toEqual(['holz']);
  });
});

describe('include/exclude controls', () => {
  it('checkbox and exclude button are independent toggles', () => {
    const pair = ['types', 'not_types'] as const;
    let q = toggleInclude(emptyQuery(), [...pair], 'stl');
    expect(q.types).toEqual(['stl']);
    q = toggleExclude(q, [...pair], 'stl');
    expect(q.types).toEqual([]);
    expect(q.not_types).toEqual(['stl']);
    q = toggleInclude(q, [...pair], 'stl');
    expect(q.types).toEqual(['stl']);
    expect(q.not_types).toEqual([]);
  });

  it('tags: AND by default, OR mode groups them', () => {
    let q = toggleTagInclude(toggleTagInclude(emptyQuery(), 'holz'), 'acryl');
    expect(tagMode(q)).toBe('all');
    q = setTagMode(q, 'any');
    expect(q.tags).toEqual([['holz', 'acryl']]);
    q = toggleTagInclude(q, 'glas');
    expect(q.tags).toEqual([['holz', 'acryl', 'glas']]);
    q = toggleTagExclude(q, 'holz');
    expect(q.tags).toEqual([['acryl', 'glas']]);
    expect(q.not_tags).toEqual(['holz']);
  });

  it('clearing filters keeps the search words', () => {
    const q = { ...emptyQuery(), text: ['fuchs'], categories: ['cad'], favorite: true };
    expect(hasFilters(q)).toBe(true);
    const c = clearFilters(q);
    expect(c.text).toEqual(['fuchs']);
    expect(hasFilters(c)).toBe(false);
  });
});

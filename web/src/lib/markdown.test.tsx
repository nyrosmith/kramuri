import { describe, expect, it } from 'vitest';
import { isValidElement } from 'react';
import { inline, parseBlocks } from './markdown';

describe('parseBlocks', () => {
  it('splits headings, lists, code and paragraphs', () => {
    const md = [
      '### Added',
      '- First',
      '  continued',
      '- Second',
      '',
      'Some text',
      'on two lines',
      '',
      '1. One',
      '2. Two',
      '```',
      'kramuri --help',
      '```',
    ].join('\n');
    expect(parseBlocks(md)).toEqual([
      { kind: 'h', level: 3, text: 'Added' },
      { kind: 'ul', items: ['First continued', 'Second'] },
      { kind: 'p', text: 'Some text on two lines' },
      { kind: 'ol', items: ['One', 'Two'] },
      { kind: 'code', text: 'kramuri --help' },
    ]);
  });
});

describe('inline', () => {
  it('renders code, bold and only http(s) links', () => {
    const parts = inline('Use `x`, **now** [docs](https://a.b/c) [bad](javascript:alert(1))');
    expect(parts.filter(isValidElement).map((e) => e.type)).toEqual(['code', 'strong', 'a']);
    expect(parts.join('')).toContain('[bad](javascript:alert(1))');
  });
});

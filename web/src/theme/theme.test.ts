import { describe, expect, it } from 'vitest';
import { CONTRAST_PAIRS, TOKEN_NAMES } from './schema';
import { BUILTIN_THEMES, resolveTokens, validateTheme } from './loader';
import { contrastRatio, parseColor } from './color';

describe('built-in themes', () => {
  for (const [id, theme] of Object.entries(BUILTIN_THEMES)) {
    it(`${id} defines every token with a valid value`, () => {
      const { theme: validated, problems } = validateTheme(theme);
      expect(problems).toEqual([]);
      for (const name of TOKEN_NAMES) {
        expect(validated?.tokens[name], name).toBeTruthy();
      }
    });

    it(`${id} meets WCAG AA contrast`, () => {
      const tokens = resolveTokens(theme);
      const failures: string[] = [];
      for (const [fg, bg, min] of CONTRAST_PAIRS) {
        const f = parseColor(tokens[fg]);
        const b = parseColor(tokens[bg]);
        expect(f, fg).not.toBeNull();
        expect(b, bg).not.toBeNull();
        const ratio = contrastRatio(f!, b!);
        if (ratio < min) failures.push(`${fg} on ${bg}: ${ratio.toFixed(2)} < ${min}`);
      }
      expect(failures).toEqual([]);
    });
  }
});

describe('validateTheme', () => {
  it('drops unknown and invalid tokens and reports them', () => {
    const { theme, problems } = validateTheme({
      name: 'Test',
      schemaVersion: 1,
      base: 'dark',
      tokens: {
        'color-accent': '#ff0000',
        'color-text': 'red; } body { display: none',
        'space-1': 'url(evil)',
        'no-such-token': '1px',
      },
    });
    expect(theme?.tokens).toEqual({ 'color-accent': '#ff0000' });
    expect(problems).toHaveLength(3);
  });

  it('falls back to the base theme for missing tokens', () => {
    const { theme } = validateTheme({ name: 'X', schemaVersion: 1, base: 'dark', tokens: {} });
    expect(resolveTokens(theme!)['color-bg']).toBe(BUILTIN_THEMES.dark.tokens['color-bg']);
  });

  it('rejects files without required metadata', () => {
    expect(validateTheme({ tokens: {} }).theme).toBeNull();
    expect(validateTheme('nope').theme).toBeNull();
  });
});

describe('parseColor', () => {
  it('parses hex and rgb syntaxes', () => {
    expect(parseColor('#fff')).toEqual({ r: 255, g: 255, b: 255, a: 1 });
    expect(parseColor('rgb(0 0 0 / 50%)')).toEqual({ r: 0, g: 0, b: 0, a: 0.5 });
    expect(parseColor('rgba(10, 20, 30, 0.2)')).toEqual({ r: 10, g: 20, b: 30, a: 0.2 });
    expect(parseColor('nonsense')).toBeNull();
  });
});

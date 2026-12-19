import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const css = readFileSync(resolve(process.cwd(), 'src/styles.css'), 'utf8');

const source = import.meta.glob('../src/**/*.{ts,tsx}', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;

function tokens(selector: string): Record<string, string> {
  const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const block = css.match(new RegExp(`${escaped}\\s*\\{([^}]*)\\}`));
  if (!block) {
    throw new Error(`missing block ${selector}`);
  }
  const out: Record<string, string> = {};
  for (const [, name, value] of block[1].matchAll(/(--[\w-]+)\s*:\s*([^;]+);/g)) {
    out[name.trim()] = value.trim();
  }
  return out;
}

function hex(value: string): [number, number, number] {
  const raw = value.replace('#', '');
  const full = raw.length === 3 ? [...raw].map((char) => char + char).join('') : raw;
  return [0, 2, 4].map((offset) => parseInt(full.slice(offset, offset + 2), 16) / 255) as [
    number,
    number,
    number,
  ];
}

function luminance(value: string): number {
  const linear = (channel: number) =>
    channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4;
  const [r, g, b] = hex(value).map(linear) as [number, number, number];
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contrast(a: string, b: string): number {
  const first = luminance(a);
  const second = luminance(b);
  return (Math.max(first, second) + 0.05) / (Math.min(first, second) + 0.05);
}

const palettes = ['graphite', 'catppuccin', 'nord', 'isa101', 'unifi'] as const;

function paletteTokens(palette: (typeof palettes)[number], scheme: 'dark' | 'light') {
  let merged: Record<string, string> = { ...tokens(':root') };
  if (scheme === 'light') {
    merged = { ...merged, ...tokens("html[data-mantine-color-scheme='light']") };
  }
  if (palette !== 'graphite') {
    merged = {
      ...merged,
      ...tokens(`html[data-deck-theme='${palette}'][data-mantine-color-scheme='${scheme}']`),
    };
  }
  return merged;
}

describe('colour palettes', () => {
  it('defines every palette for both schemes with the semantic token set', () => {
    for (const palette of palettes) {
      for (const scheme of ['dark', 'light'] as const) {
        const values = paletteTokens(palette, scheme);
        for (const token of [
          'bg',
          'bg-raised',
          'panel',
          'panel-strong',
          'line',
          'line-strong',
          'ink',
          'dim',
          'muted',
          'accent',
          'accent-fill',
          'on-accent',
          'ok',
          'warn',
          'alarm',
          'info',
          'popover',
          'plot',
          'input',
          'code-bg',
        ]) {
          expect(values[`--deck-${token}`], `${palette} ${scheme} --deck-${token}`).toMatch(
            /^#[0-9a-f]{6}$/i,
          );
        }
      }
    }
  });

  it('keeps text and status contrasts readable in every palette and scheme', () => {
    const pairs: Array<[string, string, number]> = [
      ['ink', 'bg', 4.5],
      ['ink', 'panel', 4.5],
      ['dim', 'bg', 4.5],
      ['dim', 'panel', 4.5],
      ['muted', 'panel', 3],
      ['accent', 'bg', 3],
      ['accent', 'panel', 3],
      ['ok', 'panel', 3],
      ['warn', 'panel', 3],
      ['alarm', 'panel', 3],
      ['info', 'panel', 3],
      ['on-accent', 'accent-fill', 4.5],
    ];
    for (const palette of palettes) {
      for (const scheme of ['dark', 'light'] as const) {
        const values = paletteTokens(palette, scheme);
        for (const [foreground, background, minimum] of pairs) {
          const ratio = contrast(values[`--deck-${foreground}`], values[`--deck-${background}`]);
          expect(
            ratio,
            `${palette} ${scheme}: ${foreground} on ${background}`,
          ).toBeGreaterThanOrEqual(minimum);
        }
      }
    }
  });
});

describe('flat console styling', () => {
  it('avoids blur, gradients, keyframes and running animations', () => {
    expect(css).not.toContain('backdrop-filter');
    expect(css).not.toContain('gradient(');
    expect(css).not.toContain('@keyframes');
    expect(css).not.toMatch(/(^|[;\s])animation\s*:/);
    expect(css).not.toContain('deck-pulse');
    expect(css).toContain('@media (prefers-reduced-motion: reduce)');
  });

  it('uses only semantic deck tokens in source and styles', () => {
    const legacy = /--deck-(cyan|amber|mint|violet|red|glow|raised)\b/;
    expect(css).not.toMatch(legacy);
    for (const [file, text] of Object.entries(source)) {
      if (file.includes('.test.')) {
        continue;
      }
      expect(text, file).not.toMatch(legacy);
    }
  });

  it('keeps the markup free of retired decoration hooks', () => {
    for (const [file, text] of Object.entries(source)) {
      expect(text, file).not.toContain('empty-radar');
      expect(text, file).not.toContain('className="swatch"');
    }
  });

  it('lets enlarged modals override Mantine\'s flex modal size', () => {
    for (const [selector, width] of [
      ['.matrix-modal', 'min(1600px, 96vw)'],
      ['.workspace-modal', 'min(1280px, 96vw)'],
    ] as const) {
      const rule = css.match(new RegExp(`\\${selector.replace('.', '')}\\s*\\{[^}]*\\}`))?.[0] ?? '';
      expect(rule).toContain('flex: 0 0 auto');
      expect(rule).toContain(`width: ${width} !important`);
      expect(rule).toContain(`max-width: ${width} !important`);
    }
  });
});

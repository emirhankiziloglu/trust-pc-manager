import { describe, expect, it } from 'vitest';
import { keys, translate } from './i18n';
import { bytes, crumbs, errorText, fold, percent, pickDuplicates, reasonText, shortcutText } from './util';
import type { T } from './i18n';

const t: T = (k, v) => translate('en', k, v);

describe('texts', () => {
  it('has the same placeholders in both languages and no empty text', () => {
    const vars = (s: string) => (s.match(/\{\w+\}/g) ?? []).sort().join();
    for (const k of keys) {
      const [tr, en] = [translate('tr', k), translate('en', k)];
      expect(tr && en, k).toBeTruthy();
      expect(vars(tr), k).toBe(vars(en));
      expect(en, k).not.toMatch(/\[|\|/);
    }
  });
  it('formats numbers for the language', () => {
    expect(translate('tr', 'files', { n: 12345 })).toBe('12.345 dosya');
    expect(translate('en', 'files', { n: 12345 })).toBe('12,345 files');
    expect(translate('en', 'find.startup_missing.bad', { n: 1 })).toBe('1 entry tries to start a program that no longer exists');
  });
});

describe('helpers', () => {
  it('searches without caring about case or Turkish letters', () => {
    for (const s of ['Istanbul', 'ıstanbul', 'İSTANBUL', 'istanbul']) expect(fold(s)).toBe('istanbul');
    expect(fold('Görsel Şablon Çağ')).toBe('gorsel sablon cag');
  });
  it('formats sizes', () => {
    expect(bytes(0, 'en')).toBe('0 B');
    expect(bytes(1536 * 1024 * 1024, 'tr')).toBe('1,5 GB');
    expect(bytes(1536 * 1024 * 1024, 'en')).toBe('1.5 GB');
  });
  it('names shortcuts', () => {
    const none = { ctrl: false, alt: false, shift: false, win: false };
    expect(shortcutText({ ...none, ctrl: true, shift: true, vk: 49 })).toBe('Ctrl + Shift + 1');
    expect(shortcutText({ ...none, vk: 120 })).toBe('F9');
    expect(shortcutText({ ...none, alt: true, vk: 186 })).toBe('Alt');
  });
  it('writes percentages the way each language does', () => {
    expect(percent(60, 'tr')).toBe('%60');
    expect(percent(60.44, 'en', 1)).toBe('60.4%');
  });
  it('explains known errors and shows unknown ones', () => {
    expect(errorText({ code: 'elevation_declined' }, t)).toContain('declined');
    expect(errorText({ code: 'io', detail: 'C:\\x' }, t)).toContain('C:\\x');
    expect(errorText('boom', t)).toContain('boom');
  });
  it('explains why a rule did not run', () => {
    expect(reasonText('chrome.exe', t)).toBe('chrome is running');
    expect(reasonText('the administrator prompt was declined', t)).toBe('Windows approval was declined');
  });
  it('always leaves one copy per group', () => {
    const files = [1, 3, 2].map((m) => ({ path: `f${m}`, modified: m }));
    const same = ['a', 'b'].map((p) => ({ path: p, modified: 5 }));
    const groups = [{ id: 'x', size: 1, files }, { id: 'y', size: 1, files: same }];
    expect([...pickDuplicates(groups, 'newest')].sort()).toEqual(['a', 'f1', 'f2']);
    expect([...pickDuplicates(groups, 'oldest')].sort()).toEqual(['b', 'f2', 'f3']);
  });
  it('builds breadcrumbs from a drive and from a folder', () => {
    expect(crumbs('C:\\', 'C:\\Users\\me').map((c) => c.path)).toEqual(['C:\\', 'C:\\Users', 'C:\\Users\\me']);
    expect(crumbs('D:\\a', 'D:\\a').length).toBe(1);
  });
});

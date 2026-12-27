import type { ApiError, Group, Shortcut } from './api';
import type { Key, Lang, T } from './i18n';
import { isKey } from './i18n';

export function bytes(n: number, lang: Lang): string {
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let i = 0;
  while (n >= 1024 && i < units.length - 1) {
    n /= 1024;
    i++;
  }
  return `${n.toLocaleString(lang, { maximumFractionDigits: i < 2 || n >= 100 ? 0 : 1 })} ${units[i]}`;
}

/** For searching: "Istanbul", "ıstanbul" and "İSTANBUL" are the same, and so are "gorsel" and "Görsel". */
export const fold = (s: string) => s.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase().replaceAll('ı', 'i');

/** Takes 0 to 100. Turkish writes %60, English 60%. */
export const percent = (n: number, lang: Lang, digits = 0) =>
  (n / 100).toLocaleString(lang, { style: 'percent', minimumFractionDigits: digits, maximumFractionDigits: digits });

export const date = (ms: number, lang: Lang, time = false) =>
  ms ? new Date(ms).toLocaleString(lang, { dateStyle: 'medium', ...(time && { timeStyle: 'short' }) }) : '–';

export function errorText(e: unknown, t: T): string {
  const err = e as Partial<ApiError> | null;
  if (err && typeof err === 'object' && typeof err.code === 'string') {
    const key = `err.${err.code}`;
    if (err.code === 'shortcut_taken' && !err.detail) return t('err.shortcut_other');
    if (isKey(key)) return t(key, { d: err.detail ?? '' });
  }
  return t('err.unknown', { d: typeof e === 'string' ? e : JSON.stringify(e) });
}

const named: Record<number, string> = {
  19: 'Pause', 32: 'Space', 33: 'Page Up', 34: 'Page Down', 35: 'End', 36: 'Home', 37: '←', 38: '↑', 39: '→', 40: '↓', 44: 'Print Screen', 45: 'Insert', 46: 'Delete',
  106: 'Num *', 107: 'Num +', 109: 'Num -', 110: 'Num .', 111: 'Num /',
};
/** Name of a key a shortcut can use; empty for keys that differ per keyboard and for Ctrl, Alt and the like. */
export function keyName(vk: number): string {
  if ((vk >= 48 && vk <= 57) || (vk >= 65 && vk <= 90)) return String.fromCharCode(vk);
  if (vk >= 96 && vk <= 105) return `Num ${vk - 96}`;
  if (vk >= 112 && vk <= 135) return `F${vk - 111}`;
  return named[vk] ?? '';
}
export const shortcutText = (s: Shortcut) => [s.ctrl && 'Ctrl', s.alt && 'Alt', s.shift && 'Shift', s.win && 'Win', keyName(s.vk)].filter(Boolean).join(' + ');

export const cancelled = (e: unknown) => (e as ApiError | null)?.code === 'cancelled';

/** Reasons inside a report are plain text from Rust: a program name or an error. */
export function reasonText(why: string, t: T): string {
  if (/\.exe$/i.test(why)) return t('why.running', { d: why.replace(/\.exe$/i, '') });
  if (why.includes('prompt was declined')) return t('why.declined');
  return why;
}

/** Selects all copies but one per group. */
export function pickDuplicates(groups: Group[], keep: 'newest' | 'oldest'): Set<string> {
  const out = new Set<string>();
  for (const g of groups) {
    const sorted = [...g.files].sort((a, b) => a.modified - b.modified || a.path.localeCompare(b.path));
    const stay = keep === 'newest' ? sorted.at(-1) : sorted[0];
    for (const f of g.files) if (f !== stay) out.add(f.path);
  }
  return out;
}

export const toggled = <V,>(set: ReadonlySet<V>, v: V, on = !set.has(v)): Set<V> => {
  const next = new Set(set);
  if (on) next.add(v);
  else next.delete(v);
  return next;
};

/** Steps from a root to a folder below it, for the breadcrumb. */
export function crumbs(root: string, path: string): { name: string; path: string }[] {
  const base = root.replace(/\\$/, '');
  const out = [{ name: base, path: root }];
  let at = base;
  for (const part of path.slice(base.length).split('\\').filter(Boolean)) {
    at += `\\${part}`;
    out.push({ name: part, path: at });
  }
  return out;
}

export const key = (k: string): Key => {
  if (!isKey(k)) throw new Error(`missing text: ${k}`);
  return k;
};

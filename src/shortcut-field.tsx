import { useEffect, useRef, useState } from 'react';
import type { KeyboardEvent } from 'react';
import { TextField } from '@mui/material';
import { listen } from '@tauri-apps/api/event';
import { api } from './api';
import type { Shortcut } from './api';
import { useApp } from './app-context';
import { keyName, shortcutText } from './util';

const PRINT = 44;

/** Takes the next key combination. Tab, Enter and Esc alone keep their usual meaning. */
export function ShortcutField({ value, taken, onChange, small }: { value: Shortcut | null; taken: (id: string) => void; onChange: (s: Shortcut) => void; small?: boolean }) {
  const { t } = useApp();
  const [held, setHeld] = useState('');
  const [focused, setFocused] = useState(false);
  // Keys that are already in use never reach this window; Windows hands them to the engine.
  const report = useRef(taken);
  report.current = taken;
  useEffect(() => {
    if (!focused) return;
    void api.recordShortcut(true);
    const off = listen<string>('shortcut', (e) => report.current(e.payload));
    return () => { void api.recordShortcut(false); void off.then((f) => f()); };
  }, [focused]);
  const read = (e: KeyboardEvent): Shortcut => ({ ctrl: e.ctrlKey, alt: e.altKey, shift: e.shiftKey, win: e.metaKey, vk: e.keyCode });
  const press = (e: KeyboardEvent) => {
    const s = read(e);
    if (['Tab', 'Enter', 'Escape'].includes(e.key) && !s.ctrl && !s.alt && !s.win) return;
    e.preventDefault();
    if (keyName(s.vk)) {
      setHeld('');
      onChange(s);
    } else setHeld(shortcutText({ ...s, vk: 0 }));
  };
  const release = (e: KeyboardEvent) => {
    // Print Screen is reported only when it goes up.
    if (e.keyCode === PRINT) press(e);
    else if (held) setHeld(shortcutText({ ...read(e), vk: 0 }));
  };
  return (
    <TextField
      label={small ? undefined : t('pw.shortcut')} size={small ? 'small' : undefined} value={held || (value ? shortcutText(value) : '')} placeholder={t('pw.shortcut_press')} helperText={small ? undefined : t('pw.shortcut_help')}
      onKeyDown={press} onKeyUp={release} onFocus={() => setFocused(true)} onBlur={() => { setFocused(false); setHeld(''); }}
      slotProps={{ htmlInput: { readOnly: true, 'aria-label': t('pw.shortcut') }, inputLabel: { shrink: true } }}
    />
  );
}

import { useEffect, useRef, useState } from 'react';
import type { KeyboardEvent } from 'react';
import {
  Alert, Box, Button, Chip, Dialog, DialogActions, DialogContent, DialogTitle, FormControlLabel, IconButton, InputAdornment, Stack, Switch,
  TextField, Tooltip,
} from '@mui/material';
import DeleteIcon from '@mui/icons-material/DeleteOutlineRounded';
import EditIcon from '@mui/icons-material/EditOutlined';
import KeyIcon from '@mui/icons-material/PasswordRounded';
import HideIcon from '@mui/icons-material/VisibilityOffOutlined';
import ShowIcon from '@mui/icons-material/VisibilityOutlined';
import { listen } from '@tauri-apps/api/event';
import { api } from '../api';
import type { Password, Shortcut } from '../api';
import { useApp, useLoad, useWork } from '../app-context';
import { Empty, Failed, Loading, Page, Panel, Row } from '../ui';
import { errorText, keyName, shortcutText } from '../util';

type Draft = Omit<Password, 'shortcut'> & { secret: string; shortcut: Shortcut | null };
const blank: Draft = { id: '', name: '', username: '', secret: '', shortcut: null, with_username: false, enter: false };

/** Takes the next key combination. Tab, Enter and Esc alone keep their usual meaning. */
function ShortcutField({ value, taken, onChange }: { value: Shortcut | null; taken: (id: string) => void; onChange: (s: Shortcut) => void }) {
  const { t } = useApp();
  const [held, setHeld] = useState('');
  const [focused, setFocused] = useState(false);
  // Keys that are already in use never reach this window; Windows hands them to the engine.
  const report = useRef(taken);
  report.current = taken;
  useEffect(() => {
    if (!focused) return;
    const off = listen<string>('shortcut', (e) => report.current(e.payload));
    return () => void off.then((f) => f());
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
  return (
    <TextField
      label={t('pw.shortcut')} value={held || (value ? shortcutText(value) : '')} placeholder={t('pw.shortcut_press')} helperText={t('pw.shortcut_help')}
      onKeyDown={press} onKeyUp={(e) => held && setHeld(shortcutText({ ...read(e), vk: 0 }))} onFocus={() => setFocused(true)} onBlur={() => { setFocused(false); setHeld(''); }}
      slotProps={{ htmlInput: { readOnly: true }, inputLabel: { shrink: true } }}
    />
  );
}

function Editor({ start, names, close, saved }: { start: Draft; names: Map<string, string>; close: () => void; saved: () => Promise<void> }) {
  const { t } = useApp();
  const [d, setD] = useState(start);
  const [shown, setShown] = useState(false);
  const [error, setError] = useState('');
  const { busy, run } = useWork();
  const set = (change: Partial<Draft>) => { setD((old) => ({ ...old, ...change })); setError(''); };
  const ready = d.name.trim() && d.shortcut && (d.id || d.secret);
  const guarded = (name: string, work: () => Promise<void>) => run(name, async () => { try { await work(); } catch (e) { setError(errorText(e, t)); } });
  const show = () => guarded('show', async () => {
    if (!shown && d.id && !d.secret) {
      const secret = await api.passwordSecret(d.id);
      setD((old) => ({ ...old, secret }));
    }
    setShown(!shown);
  });
  const store = () => guarded('save', async () => {
    await api.savePassword({ ...d, secret: d.secret || null, shortcut: d.shortcut!, with_username: d.with_username && !!d.username.trim() });
    await saved();
    close();
  });
  const look = t(shown ? 'pw.hide' : 'pw.show');
  return (
    <Dialog open onClose={close} maxWidth="xs" fullWidth>
      <Box component="form" autoComplete="off" onSubmit={(e) => { e.preventDefault(); if (ready && !busy) void store(); }}>
        <DialogTitle>{t(d.id ? 'pw.edit' : 'pw.add')}</DialogTitle>
        <DialogContent>
          <Stack sx={{ gap: 2, pt: 1 }}>
            <TextField autoFocus label={t('name')} value={d.name} onChange={(e) => set({ name: e.target.value })} />
            <TextField label={t('pw.username')} value={d.username} onChange={(e) => set({ username: e.target.value })} />
            <TextField
              label={t('pw.password')} type={shown ? 'text' : 'password'} value={d.secret} onChange={(e) => set({ secret: e.target.value })} placeholder={d.id ? '••••••••' : undefined}
              slotProps={{
                htmlInput: { autoComplete: 'new-password', spellCheck: false }, inputLabel: d.id ? { shrink: true } : undefined,
                input: { endAdornment: <InputAdornment position="end"><Tooltip title={look}><IconButton size="small" edge="end" aria-label={look} onClick={show}>{shown ? <HideIcon fontSize="small" /> : <ShowIcon fontSize="small" />}</IconButton></Tooltip></InputAdornment> },
              }}
            />
            <ShortcutField value={d.shortcut} onChange={(shortcut) => set({ shortcut })} taken={(id) => id !== d.id && setError(t('err.shortcut_taken', { d: names.get(id) ?? '' }))} />
            <Box>
              <FormControlLabel disabled={!d.username.trim()} label={t('pw.with_username')} control={<Switch checked={d.with_username && !!d.username.trim()} onChange={(e) => set({ with_username: e.target.checked })} />} />
              <FormControlLabel label={t('pw.enter')} control={<Switch checked={d.enter} onChange={(e) => set({ enter: e.target.checked })} />} />
            </Box>
            {error && <Alert severity="error">{error}</Alert>}
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={close}>{t('cancel')}</Button>
          <Button type="submit" variant="contained" disabled={!ready || !!busy}>{t('pw.save')}</Button>
        </DialogActions>
      </Box>
    </Dialog>
  );
}

export function Passwords() {
  const { t, settings, save, ask } = useApp();
  const { data, error, reload } = useLoad(api.passwords);
  const { run } = useWork();
  const [editing, setEditing] = useState<Draft | null>(null);
  const remove = async (p: Password) => {
    if (!(await ask({ title: t('pw.remove_ask', { name: p.name }), text: t('pw.remove_text'), action: t('pw.remove'), danger: true }))) return;
    await run('remove', async () => { await api.removePassword(p.id); await reload(); });
  };
  const add = <Button variant="contained" onClick={() => setEditing(blank)}>{t('pw.add')}</Button>;
  const items = data?.items ?? [];
  const what = (p: Password) => [p.with_username ? p.username : '', t('pw.password'), p.enter ? 'Enter' : ''].filter(Boolean).join(' → ');
  return (
    <Page title={t('nav.passwords')} about={t('pw.about')} scroll actions={items.length > 0 && add}>
      {error ? <Failed error={error} retry={reload} /> : !data ? <Loading /> : !items.length ? <Empty icon={<KeyIcon />} title={t('pw.empty')} text={t('pw.empty_text')} action={add} /> : (
        <>
          {!settings.tray && <Alert severity="warning" action={<Button size="small" color="inherit" onClick={() => save({ tray: true })}>{t('pw.tray_on')}</Button>}>{t('pw.tray')}</Alert>}
          <Panel sx={{ flexShrink: 0 }}>
            {items.map((p) => (
              <Row
                key={p.id} title={p.name} about={what(p)}
                badges={data.refused.includes(p.id) && <Chip size="small" color="warning" variant="outlined" label={t('pw.refused')} />}
                control={
                  <>
                    <Chip label={shortcutText(p.shortcut)} />
                    <Tooltip title={t('pw.edit')}><IconButton size="small" aria-label={`${t('pw.edit')}: ${p.name}`} onClick={() => setEditing({ ...p, secret: '' })}><EditIcon fontSize="small" /></IconButton></Tooltip>
                    <Tooltip title={t('pw.remove')}><IconButton size="small" aria-label={`${t('pw.remove')}: ${p.name}`} onClick={() => remove(p)}><DeleteIcon fontSize="small" /></IconButton></Tooltip>
                  </>
                }
              />
            ))}
          </Panel>
          <Alert severity="info" sx={{ flexShrink: 0 }}>{t('pw.note')}</Alert>
        </>
      )}
      {editing && <Editor start={editing} names={new Map(items.map((p) => [p.id, p.name]))} close={() => setEditing(null)} saved={reload} />}
    </Page>
  );
}

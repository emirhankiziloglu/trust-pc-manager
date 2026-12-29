import { useEffect, useState } from 'react';
import { Alert, Box, Button, Chip, Dialog, DialogActions, DialogContent, DialogTitle, IconButton, MenuItem, Select, Stack, Switch, TextField, Tooltip, Typography } from '@mui/material';
import AddIcon from '@mui/icons-material/AddRounded';
import DeleteIcon from '@mui/icons-material/DeleteOutlineRounded';
import DownIcon from '@mui/icons-material/ArrowDownwardRounded';
import EditIcon from '@mui/icons-material/EditRounded';
import UpIcon from '@mui/icons-material/ArrowUpwardRounded';
import { api } from '../api';
import type { ColorClick, ColorFormat, Settings } from '../api';
import { useApp, useLoad } from '../app-context';
import type { Key } from '../i18n';
import { ShortcutField } from '../shortcut-field';
import { Page, Panel, Row, Section } from '../ui';

const clicks: ColorClick[] = ['edit', 'copy', 'close'];
const buttons = ['left', 'middle', 'right'] as const;
const keys: [string, Key][] = [
  ['Enter · Space', 'col.key_take'], ['← ↑ → ↓', 'col.key_move'], ['Esc · Backspace', 'shot.close'], ['I', 'col.key_new'], ['Delete', 'col.remove'],
];
const parameters = [
  ['%Re %Gr %Bl', 'col.p_rgb'], ['%Rex %ReX %Ref', 'col.p_how'], ['%Hu %Hn', 'col.p_hue'], ['%Sl %Ll', 'col.p_hsl'], ['%Sb %Va', 'col.p_hsv'], ['%Si %In', 'col.p_hsi'],
  ['%Wh %Bn', 'col.p_hwb'], ['%Cy %Ma %Ye %Bk', 'col.p_cmyk'], ['%Lc %Ca %Cb', 'col.p_lab'], ['%Lo %Oa %Ob %Oc %Oh', 'col.p_oklab'], ['%Xv %Yv %Zv', 'col.p_xyz'],
  ['%Dv %Dr', 'col.p_decimal'], ['%Na', 'col.p_name'],
] as const;

/** Adds a format, or changes the one at `index`. */
function FormatDialog({ index, color, onClose, onSave }: { index: number | null; color: string; onClose: () => void; onSave: (f: ColorFormat) => void }) {
  const { t, settings } = useApp();
  const { formats } = settings.colors;
  const old = index === null ? undefined : formats[index];
  const [name, setName] = useState(old?.name ?? '');
  const [template, setTemplate] = useState(old?.template ?? '#%ReX%GrX%BlX');
  const [preview, setPreview] = useState('');
  useEffect(() => { void api.colorWrite(color, [template]).then(([text]) => setPreview(text ?? '')); }, [color, template]);
  const taken = formats.some((f, i) => i !== index && f.name.toLowerCase() === name.trim().toLowerCase());
  const save = () => onSave({ name: name.trim(), template, shown: old?.shown ?? true });
  return (
    <Dialog open onClose={onClose} maxWidth="sm" fullWidth>
      <DialogTitle>{t(old ? 'col.format_edit' : 'col.format_add')}</DialogTitle>
      <DialogContent>
        <Stack sx={{ gap: 2, pt: 1 }}>
          <TextField autoFocus label={t('col.format_name')} value={name} error={taken} helperText={taken ? t('col.format_taken') : undefined} onChange={(e) => setName(e.target.value)} slotProps={{ htmlInput: { maxLength: 30 } }} />
          <TextField label={t('col.format_template')} value={template} helperText={t('col.format_result', { text: preview })} onChange={(e) => setTemplate(e.target.value)} slotProps={{ htmlInput: { maxLength: 150, spellCheck: false } }} />
          <Box sx={{ display: 'grid', gridTemplateColumns: 'auto 1fr', columnGap: 2, rowGap: 0.5 }}>
            {parameters.map(([p, about]) => [
              <Typography key={p} variant="body2" className="selectable" sx={{ fontWeight: 600 }}>{p}</Typography>,
              <Typography key={about} variant="body2" color="textSecondary">{t(about)}</Typography>,
            ])}
          </Box>
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>{t('cancel')}</Button>
        <Button variant="contained" disabled={taken || !name.trim() || !template.trim()} onClick={save}>{t('shot.save')}</Button>
      </DialogActions>
    </Dialog>
  );
}

export function ColorsPage() {
  const { t, settings, save, fail } = useApp();
  const c = settings.colors;
  const { data, reload } = useLoad(api.colorInfo);
  const scene = useLoad(api.colorScene).data;
  const color = scene?.history[0] ?? '#0b57c9';
  const [texts, setTexts] = useState<string[]>([]);
  const [dialog, setDialog] = useState<{ index: number | null } | null>(null);
  useEffect(() => { void api.colorWrite(color, c.formats.map((f) => f.template)).then(setTexts); }, [color, c.formats]);
  const change = async (part: Partial<Settings['colors']>) => { const ok = await save({ colors: { ...c, ...part } }); if (ok) await reload(); return ok; };
  const toggle = (which: 'show_name' | 'change_cursor' | 'editor_on_top', title: Key, about: Key) => (
    <Row title={t(title)} about={t(about)} control={<Switch checked={c[which]} onChange={(e) => change({ [which]: e.target.checked })} slotProps={{ input: { 'aria-label': t(title) } }} />} />
  );
  const swap = (i: number, j: number) => { const formats = [...c.formats]; [formats[i], formats[j]] = [formats[j]!, formats[i]!]; void change({ formats }); };
  const keep = async (f: ColorFormat) => {
    const index = dialog!.index;
    const formats = index === null ? [f, ...c.formats] : c.formats.map((old, i) => (i === index ? f : old));
    // The copied format may have got a new name.
    const format = index !== null && c.formats[index]!.name === c.format ? f.name : c.format;
    if (await change({ formats, format })) setDialog(null);
  };
  return (
    <Page
      title={t('nav.colors')} about={t('col.about')} scroll
      actions={<><Button variant="outlined" onClick={() => api.colorOpen().catch(fail)}>{t('col.open_editor')}</Button><Button variant="contained" onClick={() => api.colorPick().catch(fail)}>{t('col.pick')}</Button></>}
    >
      {c.enabled && !settings.tray && <Alert severity="warning" action={<Button size="small" color="inherit" onClick={() => save({ tray: true })}>{t('pw.tray_on')}</Button>}>{t('pw.tray')}</Alert>}
      {data?.powertoys && <Alert severity="warning">{t('col.powertoys')}</Alert>}
      <Panel sx={{ flexShrink: 0 }}>
        <Row
          title={t('pw.shortcut')} about={t('col.shortcut_about')} badges={data?.refused && <Chip size="small" color="warning" variant="outlined" label={t('pw.refused')} />}
          control={
            <>
              <Box sx={{ width: 230 }}>
                <ShortcutField
                  small value={c.shortcut} onChange={(shortcut) => change({ shortcut })}
                  taken={(other) => other !== 'colors' && fail({ code: 'shortcut_taken', detail: t(other === 'screenshot' ? 'nav.screenshot' : other === 'screenshot-text' ? 'shot.read_short' : 'nav.passwords') })}
                />
              </Box>
              <Switch checked={c.enabled} onChange={(e) => change({ enabled: e.target.checked })} slotProps={{ input: { 'aria-label': t('pw.shortcut') } }} />
            </>
          }
        />
        <Row title={t('col.start')} about={t('col.start_about')} control={
          <Select value={c.open_editor ? 'editor' : 'picker'} onChange={(e) => change({ open_editor: e.target.value === 'editor' })} sx={{ width: 230 }} inputProps={{ 'aria-label': t('col.start') }}>
            <MenuItem value="picker">{t('col.start_picker')}</MenuItem>
            <MenuItem value="editor">{t('col.start_editor')}</MenuItem>
          </Select>
        } />
        {buttons.map((b) => (
          <Row key={b} title={t(`col.${b}`)} control={
            <Select value={c[b]} onChange={(e) => change({ [b]: e.target.value })} sx={{ width: 300 }} inputProps={{ 'aria-label': t(`col.${b}`) }}>
              {clicks.map((k) => <MenuItem key={k} value={k}>{t(`col.do_${k}`)}</MenuItem>)}
            </Select>
          } />
        ))}
        <Row title={t('col.format')} about={t('col.format_about')} control={
          <Select value={c.formats.some((f) => f.name === c.format) ? c.format : c.formats[0]?.name ?? ''} onChange={(e) => change({ format: e.target.value })} sx={{ width: 300 }} inputProps={{ 'aria-label': t('col.format') }}>
            {c.formats.map((f, i) => <MenuItem key={f.name} value={f.name}>{f.name} · {texts[i]}</MenuItem>)}
          </Select>
        } />
        {toggle('show_name', 'col.show_name', 'col.show_name_about')}
        {toggle('change_cursor', 'col.change_cursor', 'col.change_cursor_about')}
        {toggle('editor_on_top', 'col.on_top', 'col.on_top_about')}
      </Panel>
      <Section title={t('col.formats')} about={t('col.formats_about')} action={<Button size="small" variant="outlined" startIcon={<AddIcon />} onClick={() => setDialog({ index: null })}>{t('col.format_add')}</Button>}>
        <Panel sx={{ flexShrink: 0 }}>
          {c.formats.map((f, i) => (
            <Row key={f.name} title={f.name} about={<span className="selectable">{texts[i]}</span>} control={
              <>
                <Tooltip title={t('col.up')}><span><IconButton size="small" disabled={!i} aria-label={`${t('col.up')} ${f.name}`} onClick={() => swap(i, i - 1)}><UpIcon fontSize="small" /></IconButton></span></Tooltip>
                <Tooltip title={t('col.down')}><span><IconButton size="small" disabled={i === c.formats.length - 1} aria-label={`${t('col.down')} ${f.name}`} onClick={() => swap(i, i + 1)}><DownIcon fontSize="small" /></IconButton></span></Tooltip>
                <Tooltip title={t('col.format_edit')}><IconButton size="small" aria-label={`${t('col.format_edit')} ${f.name}`} onClick={() => setDialog({ index: i })}><EditIcon fontSize="small" /></IconButton></Tooltip>
                <Tooltip title={t('col.remove')}><span><IconButton size="small" disabled={c.formats.length === 1} aria-label={`${t('col.remove')} ${f.name}`} onClick={() => change({ formats: c.formats.filter((_, n) => n !== i) })}><DeleteIcon fontSize="small" /></IconButton></span></Tooltip>
                <Switch checked={f.shown} onChange={(e) => change({ formats: c.formats.map((o, n) => (n === i ? { ...o, shown: e.target.checked } : o)) })} slotProps={{ input: { 'aria-label': f.name } }} />
              </>
            } />
          ))}
        </Panel>
      </Section>
      <Section title={t('col.keys')}>
        <Panel sx={{ flexShrink: 0 }}>
          <Box sx={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(330px, 1fr))', columnGap: 3, rowGap: 1, p: 2 }}>
            {[[t('col.wheel'), 'col.key_zoom'] as [string, Key], ...keys].map(([key, what]) => (
              <Stack key={key} direction="row" sx={{ alignItems: 'center', gap: 1.5 }}>
                <Box sx={{ width: 150, flexShrink: 0 }}><Chip size="small" label={key} /></Box>
                <Typography variant="body2">{t(what)}</Typography>
              </Stack>
            ))}
          </Box>
        </Panel>
      </Section>
      {dialog && <FormatDialog index={dialog.index} color={color} onClose={() => setDialog(null)} onSave={(f) => void keep(f)} />}
    </Page>
  );
}

import { Alert, Box, Button, Chip, Stack, Switch, Typography } from '@mui/material';
import { api } from '../api';
import type { Settings } from '../api';
import { useApp, useLoad } from '../app-context';
import type { Key } from '../i18n';
import { ShortcutField } from '../shortcut-field';
import { Page, Panel, Row, Section, pickFolder } from '../ui';

const keys: [string, Key][] = [
  ['Enter · Ctrl + C', 'shot.copy'], ['Ctrl + S', 'shot.save'], ['Ctrl + T', 'shot.read'], ['Ctrl + A', 'shot.key_all'], ['Ctrl + Z · Ctrl + Y', 'shot.key_undo'],
  ['← ↑ → ↓', 'shot.key_move'], ['Shift + ← ↑ → ↓', 'shot.key_size'], ['C', 'shot.key_color'], ['Shift', 'shot.key_shift'], ['Esc', 'shot.close'],
];

export function ScreenshotPage() {
  const { t, settings, save, fail } = useApp();
  const shots = settings.screenshots;
  const { data, reload } = useLoad(api.shotInfo);
  const change = async (c: Partial<Settings['screenshots']>) => { if (await save({ screenshots: { ...shots, ...c } })) await reload(); };
  const pick = async () => { const folder = await pickFolder(t('shot.folder')); if (folder) await change({ folder }); };
  const keysRow = (id: string, title: Key, about: Key, on: 'enabled' | 'text_enabled', which: 'shortcut' | 'text_shortcut') => (
    <Row
      title={t(title)} about={t(about)}
      badges={shots[on] && data?.refused.includes(id) && <Chip size="small" color="warning" variant="outlined" label={t('pw.refused')} />}
      control={
        <>
          <Box sx={{ width: 230 }}>
            <ShortcutField
              small value={shots[which]} onChange={(s) => change({ [which]: s })}
              taken={(other) => other !== id && fail({ code: 'shortcut_taken', detail: t(other === 'screenshot' ? 'nav.screenshot' : other === 'screenshot-text' ? 'shot.read_short' : other === 'colors' ? 'nav.colors' : 'nav.passwords') })}
            />
          </Box>
          <Switch checked={shots[on]} onChange={(e) => change({ [on]: e.target.checked })} slotProps={{ input: { 'aria-label': t(title) } }} />
        </>
      }
    />
  );
  return (
    <Page title={t('nav.screenshot')} about={t('shot.about')} scroll actions={<Button variant="contained" onClick={() => api.shotTake().catch(fail)}>{t('shot.take')}</Button>}>
      {(shots.enabled || shots.text_enabled) && !settings.tray && <Alert severity="warning" action={<Button size="small" color="inherit" onClick={() => save({ tray: true })}>{t('pw.tray_on')}</Button>}>{t('pw.tray')}</Alert>}
      {data?.rival && (data.rival === 'Windows'
        ? <Alert severity="warning" action={<Button size="small" color="inherit" onClick={() => api.openPage('keyboard').catch(fail)}>{t('shot.windows_settings')}</Button>}>{t('shot.rival_windows')}</Alert>
        : <Alert severity="warning">{t('shot.rival', { name: data.rival })}</Alert>)}
      {data?.powertoys && <Alert severity="warning">{t('shot.powertoys')}</Alert>}
      <Panel sx={{ flexShrink: 0 }}>
        {keysRow('screenshot', 'nav.screenshot', 'shot.enabled_about', 'enabled', 'shortcut')}
        {keysRow('screenshot-text', 'shot.read_short', 'shot.read_about', 'text_enabled', 'text_shortcut')}
        <Row title={t('shot.folder')} about={<span className="selectable">{data?.folder}</span>} control={
          <>
            <Button size="small" variant="outlined" disabled={!data} onClick={() => api.reveal(data!.folder).catch(fail)}>{t('shot.open_folder')}</Button>
            <Button size="small" variant="outlined" onClick={pick}>{t('pick_folder')}</Button>
          </>
        } />
        <Row title={t('shot.save_copies')} about={t('shot.save_copies_about')} control={<Switch checked={shots.save_copies} onChange={(e) => change({ save_copies: e.target.checked })} slotProps={{ input: { 'aria-label': t('shot.save_copies') } }} />} />
      </Panel>
      <Section title={t('shot.keys')}>
        <Panel sx={{ flexShrink: 0 }}>
          <Box sx={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(330px, 1fr))', columnGap: 3, rowGap: 1, p: 2 }}>
            {keys.map(([key, what]) => (
              <Stack key={key} direction="row" sx={{ alignItems: 'center', gap: 1.5 }}>
                <Box sx={{ width: 150, flexShrink: 0 }}><Chip size="small" label={key} /></Box>
                <Typography variant="body2">{t(what)}</Typography>
              </Stack>
            ))}
          </Box>
        </Panel>
      </Section>
      <Alert severity="info" sx={{ flexShrink: 0 }}>{t('shot.note')}</Alert>
    </Page>
  );
}

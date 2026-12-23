import { useState } from 'react';
import { Alert, Button, IconButton, LinearProgress, Switch, ToggleButton, ToggleButtonGroup, Tooltip, Typography } from '@mui/material';
import DeleteIcon from '@mui/icons-material/DeleteOutlineRounded';
import { api } from '../api';
import type { Settings } from '../api';
import { useApp, useProgress, useWork } from '../app-context';
import { Page, Panel, Row, Section, pickFolder } from '../ui';

export function SettingsPage() {
  const { t, info, settings, save, fail } = useApp();
  const { busy, run } = useWork();
  const [update, setUpdate] = useState<{ version: string; notes: string } | null>();
  const [offline, setOffline] = useState('');
  const progress = useProgress('self_update', busy === 'install');
  const check = () => run('check', async () => {
    setOffline(''); setUpdate(undefined);
    try { setUpdate(await api.checkSelf()); } catch (e) { setOffline((e as { detail?: string }).detail ?? String(e)); }
  });
  const flag = (title: string, k: 'recycle_junk' | 'tray' | 'start_with_windows' | 'check_updates', about: string, off = false) => (
    <Row title={title} about={about} control={<Switch checked={settings[k]} disabled={off} onChange={(e) => save({ [k]: e.target.checked })} slotProps={{ input: { 'aria-label': title } }} />} />
  );
  function choice<K extends 'language' | 'theme' | 'mode'>(k: K, title: string, options: [Settings[K], string][]) {
    return (
      <Row title={title} control={
        <ToggleButtonGroup exclusive size="small" color="primary" value={settings[k]} aria-label={title} onChange={(_, v) => v && save({ [k]: v })}>
          {options.map(([v, label]) => <ToggleButton key={v} value={v}>{label}</ToggleButton>)}
        </ToggleButtonGroup>
      } />
    );
  }
  const addFolder = async () => {
    const p = await pickFolder(t('set.protected'));
    if (p && !settings.protected.includes(p)) await save({ protected: [...settings.protected, p] });
  };
  return (
    <Page title={t('nav.settings')} about={t('set.about_text')} scroll>
      <Section title={t('set.look')}>
        <Panel>
          {choice('mode', t('mode.label'), [['easy', t('mode.easy')], ['expert', t('mode.expert')]])}
          {choice('theme', t('set.theme'), [['system', t('set.system')], ['light', t('set.light')], ['dark', t('set.dark')]])}
          {choice('language', t('set.language'), [['system', t('set.system')], ['tr', 'Türkçe'], ['en', 'English']])}
        </Panel>
      </Section>
      <Section title={t('set.behavior')}>
        <Panel>
          {flag(t('set.recycle'), 'recycle_junk', t('set.recycle_about'))}
          {flag(t('set.tray'), 'tray', t('set.tray_about'))}
          {flag(t('set.autostart'), 'start_with_windows', t('set.autostart_about'), !settings.tray)}
        </Panel>
      </Section>
      <Section title={t('set.protected')} about={t('set.protected_about')} action={<Button size="small" variant="outlined" onClick={addFolder}>{t('pick_folder')}</Button>}>
        <Panel>
          {!settings.protected.length && <Typography variant="body2" color="textSecondary" sx={{ p: 2 }}>{t('set.protected_none')}</Typography>}
          {settings.protected.map((p) => (
            <Row key={p} title={p} control={<Tooltip title={t('remove')}><IconButton size="small" aria-label={`${t('remove')}: ${p}`} onClick={() => save({ protected: settings.protected.filter((x) => x !== p) })}><DeleteIcon fontSize="small" /></IconButton></Tooltip>} />
          ))}
        </Panel>
      </Section>
      <Section title={t('set.update')}>
        <Panel>
          <Row title={t('set.version', { v: info.version })} about={update === null ? t('set.latest') : undefined} control={<Button size="small" variant="outlined" disabled={!!busy} loading={busy === 'check'} onClick={check}>{t('set.check')}</Button>} />
          {offline && <Alert severity="warning" sx={{ m: 2, mt: 1 }}>{t('set.update_offline')} <span className="selectable">{offline}</span></Alert>}
          {update && (
            <Row title={t('set.new', { v: update.version })} about={busy === 'install' ? <><span>{t('set.installing')}</span><LinearProgress sx={{ mt: 1 }} variant={progress?.percent != null ? 'determinate' : 'indeterminate'} value={progress?.percent ?? 0} /></> : <>{update.notes && <span style={{ whiteSpace: 'pre-wrap' }}>{update.notes}<br /></span>}{t('set.install_note')}</>}
              control={<Button size="small" variant="contained" disabled={!!busy} onClick={() => run('install', api.installSelf)}>{t('set.install')}</Button>} />
          )}
          {flag(t('set.auto_check'), 'check_updates', t('set.auto_check_about'))}
        </Panel>
      </Section>
      <Section title={t('set.about')}>
        <Panel><Row title="TRust PC Manager" about={<>{t('set.maker')}<br />{t('set.about_text')}</>} control={<Button size="small" variant="outlined" onClick={() => api.openPage('project').catch(fail)}>{t('set.project')}</Button>} /></Panel>
      </Section>
    </Page>
  );
}

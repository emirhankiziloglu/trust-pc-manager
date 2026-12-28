import { useState } from 'react';
import { Box, Button, TextField, Typography } from '@mui/material';
import { api } from '../../api';
import { useApp, useWork } from '../../app-context';
import { AdminMark, Panel, Row, Section } from '../../ui';
import { useRestore } from './Dashboard';
import { ExeList, Toggle, useBooster, useBoosterSettings } from './shared';

export function AdvancedPage() {
  const { t, settings, save } = useApp();
  const b = useBooster();
  const set = useBoosterSettings();
  const { busy, run } = useWork();
  const { busy: restoring, restore } = useRestore(b.reload);
  const [host, setHost] = useState(settings.booster.ping_host);
  const auto = (change: Partial<typeof settings.automation>) => void save({ automation: { ...settings.automation, ...change } });
  const allowed = b.status?.access !== 'needs_permission';
  const allow = (on: boolean) => run('allow', async () => { await api.allowCounting(on); await b.reload(); });
  const valid = /^[A-Za-z0-9.-]{1,253}$/.test(host.trim());
  return (
    <>
      <Panel>
        <Row title={t('gb.restore')} about={t('gb.restore_about')} control={<Button variant="contained" color="error" loading={restoring} onClick={restore}>{t('gb.restore')}</Button>} />
      </Panel>
      <Panel>
        <Toggle title={t('gb.auto')} about={t('gb.auto_about')} checked={settings.automation.game_detect} set={(game_detect) => auto({ game_detect })} />
        <Toggle title={t('game.battery')} checked={settings.automation.battery_saver} set={(battery_saver) => auto({ battery_saver })} />
        <Toggle title={t('adv_set.measure')} about={t('adv_set.measure_about')} checked={settings.booster.measure} set={(measure) => void set.booster({ measure })} />
        <Toggle title={t('adv_set.overlay')} about={t('adv_set.overlay_about')} checked={settings.booster.overlay} set={(overlay) => void set.booster({ overlay })} />
        {b.status && (
          <Row
            title={t('adv_set.counting')} badges={<AdminMark />} about={t(b.status.access === 'ready' ? 'adv_set.counting_ready' : b.status.access === 'sign_in_again' ? 'live.sign_in' : 'live.allow_about')}
            control={<Button size="small" variant="outlined" loading={!!busy} onClick={() => allow(!allowed)}>{t(allowed ? 'live.revoke' : 'live.allow_do')}</Button>}
          />
        )}
        <Row title={t('net.host')} control={(
          <Box component="form" onSubmit={(e) => { e.preventDefault(); if (valid) void set.booster({ ping_host: host.trim() }); }} sx={{ display: 'flex', gap: 1 }}>
            <TextField size="small" value={host} error={!valid} onChange={(e) => setHost(e.target.value)} sx={{ width: 180 }} slotProps={{ htmlInput: { 'aria-label': t('net.host') } }} />
            <Button type="submit" size="small" variant="outlined" disabled={!valid || host.trim() === settings.booster.ping_host} sx={{ minHeight: 40 }}>{t('lib.save')}</Button>
          </Box>
        )} />
      </Panel>
      <Section title={t('adv_set.exe_games')} about={t('adv_set.exe_games_about')}>
        <Panel sx={{ pt: 2 }}><ExeList label={t('adv_set.exe_games')} value={settings.automation.games} onChange={(games) => auto({ games })} /></Panel>
      </Section>
      <Section title={t('adv_set.limits')}>
        <Panel sx={{ p: 2, display: 'grid', gap: 1 }}>
          {(['adv_set.limit1', 'adv_set.limit2', 'adv_set.limit3', 'live.rendered'] as const).map((k) => <Typography key={k} variant="body2">{t(k)}</Typography>)}
        </Panel>
      </Section>
    </>
  );
}

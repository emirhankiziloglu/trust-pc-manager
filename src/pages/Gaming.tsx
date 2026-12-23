import { useEffect, useState } from 'react';
import { Alert, Box, Button, Chip, Stack, Switch, TextField, Typography } from '@mui/material';
import BatteryIcon from '@mui/icons-material/BatteryChargingFullRounded';
import BalanceIcon from '@mui/icons-material/BalanceRounded';
import GameIcon from '@mui/icons-material/SportsEsportsRounded';
import WorkIcon from '@mui/icons-material/WorkRounded';
import { listen } from '@tauri-apps/api/event';
import { api } from '../api';
import type { Profile, Settings } from '../api';
import { useApp, useLoad, useWork } from '../app-context';
import { Failed, Page, Panel, Row, Section } from '../ui';

const profiles = [['balanced', BalanceIcon], ['gaming', GameIcon], ['work', WorkIcon], ['battery', BatteryIcon]] as const;

function ExeList({ value, onChange }: { value: string[]; onChange: (v: string[]) => void }) {
  const { t } = useApp();
  const [text, setText] = useState('');
  const name = text.trim().replace(/^"|"$/g, '').split(/[\\/]/).at(-1) ?? '';
  const ok = /^[^<>:"|?*]+\.exe$/i.test(name);
  const add = () => {
    if (!ok) return;
    if (!value.some((v) => v.toLowerCase() === name.toLowerCase())) onChange([...value, name]);
    setText('');
  };
  return (
    <Stack sx={{ px: 2, pb: 2, gap: 1 }}>
      {value.length > 0 && <Stack direction="row" sx={{ gap: 0.75, flexWrap: 'wrap' }}>{value.map((v) => <Chip key={v} label={v} onDelete={() => onChange(value.filter((x) => x !== v))} />)}</Stack>}
      <Stack direction="row" component="form" onSubmit={(e) => { e.preventDefault(); add(); }} sx={{ gap: 1, alignItems: 'flex-start' }}>
        <TextField value={text} onChange={(e) => setText(e.target.value)} placeholder={t('game.exe')} error={!!text && !ok} helperText={text && !ok ? t('game.exe_bad') : ' '} slotProps={{ htmlInput: { 'aria-label': t('game.exe') } }} sx={{ width: 280 }} />
        <Button type="submit" variant="outlined" disabled={!ok}>{t('add')}</Button>
      </Stack>
    </Stack>
  );
}

export function Gaming() {
  const { t, settings, save, toast } = useApp();
  const { data, error, reload, setData } = useLoad(async () => ({ now: await api.profile() }));
  const { busy, run } = useWork();
  useEffect(() => {
    const off = listen('profile', () => void reload());
    return () => void off.then((f) => f());
  }, [reload]);
  const now = data?.now ?? null;
  const active = now?.profile ?? 'balanced';
  const choose = (p: Profile) => run(p, async () => {
    setData({ now: await api.setProfile(p) });
    toast(p === 'balanced' ? t('game.ended') : t('game.on', { name: t(`profile.${p}`) }));
  });
  const game = (change: Partial<Settings['gaming']>) => save({ gaming: { ...settings.gaming, ...change } });
  const auto = (change: Partial<Settings['automation']>) => save({ automation: { ...settings.automation, ...change } });
  const toggle = (title: string, checked: boolean, set: (on: boolean) => void) => (
    <Row title={title} control={<Switch checked={checked} onChange={(e) => set(e.target.checked)} slotProps={{ input: { 'aria-label': title } }} />} />
  );
  return (
    <Page title={t('nav.gaming')} about={t('game.about')} scroll>
      {error && <Failed error={error} retry={reload} />}
      <Box sx={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(190px, 1fr))', gap: 1.5 }}>
        {profiles.map(([p, Icon]) => {
          const on = active === p;
          return (
            <Stack key={p} sx={{ p: 2, gap: 0.5, border: 1, borderColor: on ? 'primary.main' : 'divider', borderRadius: 4, bgcolor: on ? 'tonal.main' : 'background.paper', color: on ? 'tonal.text' : 'text.primary', transition: 'background-color .25s, border-color .25s' }}>
              <Icon sx={{ fontSize: 28, color: on ? 'tonal.text' : 'primary.main', mb: 0.5 }} />
              <Typography variant="h6" component="h2">{t(`profile.${p}`)}</Typography>
              <Typography variant="body2" sx={{ flex: 1, opacity: on ? 1 : 0.8 }}>{t(`profile.${p}.about`)}</Typography>
              {on
                ? <Typography variant="subtitle2" sx={{ minHeight: 32, mt: 1, display: 'flex', alignItems: 'center' }}>{t(now?.automatic ? 'game.auto' : 'game.active')}</Typography>
                : <Button size="small" variant="outlined" disabled={busy !== null || !data} onClick={() => choose(p)} sx={{ mt: 1, alignSelf: 'flex-start' }}>{t('game.activate')}</Button>}
            </Stack>
          );
        })}
      </Box>
      <Section title={t('game.options')}>
        <Panel>
          {toggle(t('game.best_power'), settings.gaming.best_power, (v) => game({ best_power: v }))}
          {toggle(t('game.game_mode'), settings.gaming.game_mode, (v) => game({ game_mode: v }))}
          {toggle(t('game.mute'), settings.gaming.mute_notifications, (v) => game({ mute_notifications: v }))}
          {toggle(t('game.no_recording'), settings.gaming.no_recording, (v) => game({ no_recording: v }))}
          <Row title={t('game.close')} about={t('game.close_about')} />
          <ExeList value={settings.gaming.close} onChange={(close) => game({ close })} />
        </Panel>
      </Section>
      <Section title={t('game.automation')}>
        <Panel>
          {toggle(t('game.battery'), settings.automation.battery_saver, (v) => auto({ battery_saver: v }))}
          {toggle(t('game.detect'), settings.automation.game_detect, (v) => auto({ game_detect: v }))}
          {settings.automation.game_detect && <><Row title={t('game.games')} /><ExeList value={settings.automation.games} onChange={(games) => auto({ games })} /></>}
        </Panel>
        {(settings.automation.battery_saver || settings.automation.game_detect) && !settings.tray && <Alert severity="info" sx={{ mt: 1.5 }}>{t('game.tray_hint')}</Alert>}
      </Section>
    </Page>
  );
}

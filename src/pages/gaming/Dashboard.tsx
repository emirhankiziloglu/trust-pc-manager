import { useState } from 'react';
import { Alert, Box, Button, Stack, Typography } from '@mui/material';
import GameIcon from '@mui/icons-material/SportsEsportsRounded';
import { api } from '../../api';
import type { Restored } from '../../api';
import { useApp, useLoad, useWork } from '../../app-context';
import { Panel, Row, Section } from '../../ui';
import { bytes, date, percent } from '../../util';
import { StartDialog } from './Plan';
import { AdviceList, Tile, Toggle, num, tiles, useBooster, useBoosterSettings } from './shared';

/** Says what came back, what stayed on purpose and what did not work. */
export function useRestore(done: () => Promise<void>) {
  const { t, toast } = useApp();
  const { busy, run } = useWork();
  const say = (r: Restored) => {
    if (r.failed.length) toast(t('gb.restore_failed', { d: r.failed.map((f) => f[0]).join(', ') }), 'error');
    else if (r.changed_since.length) toast(t('gb.restored_kept', { d: r.changed_since.join(', ') }), 'info');
    else toast(t('gb.restored'));
  };
  return { busy: busy !== null, restore: () => run('restore', async () => { say(await api.restoreAll()); await done(); }) };
}

export function Dashboard() {
  const { t, lang, settings, save, fail } = useApp();
  const b = useBooster();
  const { game } = useBoosterSettings();
  const [ask, setAsk] = useState(false);
  const { busy, restore } = useRestore(b.reload);
  const { data } = useLoad(async () => ({ advice: await api.advice(), list: await api.sessions() }));
  const live = b.live.at(-1);
  const on = b.now?.profile === 'gaming';
  const running = live?.games ?? [];
  const names = Object.fromEntries([...(data?.list.sessions ?? []).map((s) => [s.game.id, s.game.name] as const), ...(b.games ?? []).map((g) => [g.id, g.name] as const)]);
  const last = data?.list.sessions.find((s) => s.method !== 'imported');
  const r = live?.reading;
  const title = on ? (b.now?.game ? t('gb.on_game', { name: b.now.game.name }) : t('gb.on')) : t('gb.off');
  const about = on
    ? t('gb.on_about', { preset: t(`preset.${b.now!.preset}`), quiet: live?.quiet ?? 0, paused: live?.paused ?? 0 })
    : b.now ? t('gb.other_profile', { name: t(`profile.${b.now.profile}`) }) : t(settings.automation.game_detect ? 'gb.off_auto' : 'gb.off_manual');
  return (
    <>
      {!!b.status?.unfinished && (
        <Alert severity="warning" action={<Button size="small" color="inherit" loading={busy} onClick={restore}>{t('gb.restore')}</Button>}>{t('gb.unfinished', { n: b.status.unfinished })}</Alert>
      )}
      <Stack direction="row" sx={{ p: 2.5, gap: 2, alignItems: 'center', flexWrap: 'wrap', borderRadius: 4, border: 1, borderColor: on ? 'primary.main' : 'divider', bgcolor: on ? 'tonal.main' : 'background.paper', color: on ? 'tonal.text' : 'text.primary', transition: 'background-color .25s, border-color .25s' }}>
        <GameIcon sx={{ fontSize: 40, color: on ? 'tonal.text' : 'primary.main' }} />
        <Box sx={{ flex: '1 1 260px', minWidth: 0 }}>
          <Typography variant="h5" component="h2">{title}</Typography>
          <Typography sx={{ opacity: 0.85 }} aria-live="polite">{about}</Typography>
        </Box>
        {on
          ? <Button variant="contained" loading={busy} onClick={restore}>{t('gb.end')}</Button>
          : <Button variant="contained" size="large" onClick={() => setAsk(true)}>{t('gb.start')}</Button>}
      </Stack>
      {on && !!b.now?.notes?.length && <Alert severity="info">{t('gb.notes')}: {b.now.notes.join(' · ')}</Alert>}
      <Panel>
        <Toggle title={t('gb.auto')} about={t('gb.auto_about')} checked={settings.automation.game_detect} set={(v) => save({ automation: { ...settings.automation, game_detect: v } })} />
      </Panel>
      {settings.automation.game_detect && !settings.tray && <Alert severity="info">{t('game.tray_hint')}</Alert>}
      {running.length > 0 && (
        <Section title={`${t('gb.playing')}: ${running.map((g) => g.name).join(', ')}`} action={<Button size="small" onClick={() => b.open('live')}>{t('gb.tab.live')}</Button>}>
          <Box sx={tiles}>
            <Tile name={t('live.fps')} value={num(live?.now.fps, lang)} about={live?.counting === 'off' ? t('live.no_permission') : undefined} />
            <Tile name={t('live.low1')} value={num(live?.now.low1, lang)} />
            <Tile name={t('live.gpu')} value={r?.gpu == null ? '–' : percent(r.gpu, lang)} about={r?.gpu_temp == null ? undefined : `${num(r.gpu_temp, lang)} °C`} />
            <Tile name={t('live.cpu')} value={r?.cpu == null ? '–' : percent(r.cpu, lang)} />
            <Tile name={t('live.ram')} value={r ? percent((r.mem_used / Math.max(1, r.mem_total)) * 100, lang) : '–'} about={r ? bytes(r.mem_used, lang) : undefined} />
          </Box>
        </Section>
      )}
      <Section title={t('gb.advice')}>
        {data?.advice.length ? (
          <AdviceList items={data.advice} games={names} action={(a) => {
            if (a.id.startsWith('boost_') && a.game && !settings.booster.games[a.game]?.off) return <Button size="small" variant="outlined" onClick={() => game(a.game!, { off: true })}>{t('bench.switch_off')}</Button>;
            if (a.id === 'background') return <Button size="small" variant="outlined" onClick={() => b.open('background')}>{t('gb.tab.background')}</Button>;
            if (a.id === 'refresh') return <Button size="small" variant="outlined" onClick={() => void api.openPage('display').catch(fail)}>{t('open')}</Button>;
            return null;
          }} />
        ) : <Panel><Typography variant="body2" color="textSecondary" sx={{ p: 2 }}>{t('gb.advice_none')}</Typography></Panel>}
      </Section>
      {last && (
        <Section title={t('gb.last')} action={<Button size="small" onClick={() => b.open('sessions')}>{t('gb.tab.sessions')}</Button>}>
          <Panel>
            <Row title={last.game.name} about={date(last.start, lang, true)} control={<Typography variant="body2">{num(last.stats.avg_fps, lang)} FPS · {t('live.low1')} {num(last.stats.low1, lang)}</Typography>} />
          </Panel>
        </Section>
      )}
      <StartDialog open={ask} game={running[0] ? { id: running[0].id, name: running[0].name } : null} onClose={() => setAsk(false)} onStarted={() => void b.reload()} />
    </>
  );
}

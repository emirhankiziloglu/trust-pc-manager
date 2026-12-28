import { useMemo } from 'react';
import { Alert, Box, Button, Stack, Typography } from '@mui/material';
import SpeedIcon from '@mui/icons-material/SpeedRounded';
import { api } from '../../api';
import { useApp, useLoad, useWork } from '../../app-context';
import { AdminMark, Empty, Loading, Panel, Row, Section } from '../../ui';
import { bytes, percent } from '../../util';
import { LIVE_POINTS, LineChart, Tile, Toggle, num, tiles, useBooster, useBoosterSettings } from './shared';

/** What stands between the user and a number, with both ways around it. */
export function CountingAccess() {
  const { t } = useApp();
  const b = useBooster();
  const { busy, run } = useWork();
  const live = b.live.at(-1);
  if (!b.status) return null;
  if (live?.counting === 'helper') {
    return <Alert severity="success" action={<Button size="small" color="inherit" loading={!!busy} onClick={() => run('stop', () => api.countWithHelper(false))}>{t('live.stop_helper')}</Button>}>{t('live.helper_on')}</Alert>;
  }
  if (b.status.access === 'ready') return null;
  const once = <Button size="small" variant="outlined" disabled={!!busy && busy !== 'once'} loading={busy === 'once'} onClick={() => run('once', () => api.countWithHelper(true))}>{t('live.once_do')}</Button>;
  if (b.status.access === 'sign_in_again') return <Alert severity="info" action={once}>{t('live.sign_in')}</Alert>;
  return (
    <Panel>
      <Row title={t('live.permission')} about={t('live.permission_about')} />
      <Row title={t('live.allow')} badges={<AdminMark />} about={t('live.allow_about')} control={<Button size="small" variant="contained" disabled={!!busy && busy !== 'allow'} loading={busy === 'allow'} onClick={() => run('allow', async () => { await api.allowCounting(true); await b.reload(); })}>{t('live.allow_do')}</Button>} />
      <Row title={t('live.once')} badges={<AdminMark />} about={t('live.once_about')} control={once} />
    </Panel>
  );
}

function Connection() {
  const { t, lang, settings } = useApp();
  const { busy, run } = useWork();
  const { data, setData } = useLoad<Awaited<ReturnType<typeof api.ping>> | null>(async () => null);
  const l = data?.link;
  const unsteady = (x: NonNullable<typeof l>) => x.lost / Math.max(1, x.sent) >= 0.02 || (x.jitter ?? 0) > 12;
  const verdict = !l ? null : l.ping === null ? 'net.dead' : !unsteady(l) ? 'net.good' : data.router && unsteady(data.router) ? 'net.bad_home' : 'net.bad_line';
  const ms = (v: number | null | undefined) => num(v, lang, v != null && v < 10 ? 1 : 0);
  return (
    <Section title={t('net.title')} about={t('net.about', { host: settings.booster.ping_host })} action={<Button size="small" variant="outlined" loading={!!busy} onClick={() => run('ping', async () => setData(await api.ping()))}>{t('net.run')}</Button>}>
      {l && verdict && (
        <Stack sx={{ gap: 1.5 }}>
          <Alert severity={verdict === 'net.good' ? 'success' : 'warning'}>{t(verdict)}</Alert>
          <Box sx={tiles}>
            <Tile name={t('net.ping')} value={ms(l.ping)} unit="ms" />
            <Tile name={t('net.jitter')} value={ms(l.jitter)} unit="ms" />
            <Tile name={t('net.loss')} value={percent((l.lost / Math.max(1, l.sent)) * 100, lang)} />
            {data.router && <Tile name={t('net.router')} value={ms(data.router.ping)} unit="ms" />}
          </Box>
        </Stack>
      )}
    </Section>
  );
}

export function LivePage() {
  const { t, lang, settings, expert } = useApp();
  const b = useBooster();
  const set = useBoosterSettings();
  const live = b.live.at(-1);
  const times = useMemo(() => {
    const all = b.live.slice(-12).flatMap((l) => l.now.times);
    // More points than pixels show nothing more: keep the worst of each group, spikes are what matters.
    const step = Math.max(1, Math.ceil(all.length / 600));
    return Array.from({ length: Math.ceil(all.length / step) }, (_, i) => Math.max(...all.slice(i * step, (i + 1) * step)));
  }, [b.live]);
  if (!live) return <Loading />;
  const r = live.reading;
  const fps = b.live.map((l) => l.now.fps);
  const hot = r?.gpu_limit === 'heat' ? t('live.limit_heat') : undefined;
  const ago = (i: number) => t('live.ago', { n: b.live.length - 1 - i });
  const facts = [r?.gpu_temp != null && `${num(r.gpu_temp, lang)} °C`, r?.gpu_limit === 'power' && t('live.limit_power'), r?.gpu_mhz && `${num(r.gpu_mhz, lang)} MHz`].filter(Boolean).join(' · ');
  const cpu = [r?.cpu_core != null && t('live.cpu_core', { v: percent(r.cpu_core, lang) }), r?.cpu_mhz && `${num(r.cpu_mhz / 1000, lang, 1)} GHz`].filter(Boolean).join(' · ');
  const rate = (v: [number, number]) => `↓ ${bytes(v[0], lang)}/s  ↑ ${bytes(v[1], lang)}/s`;
  return (
    <>
      <CountingAccess />
      {live.games.length ? (
        <Section title={live.games.map((g) => g.name).join(', ')}>
          <Stack sx={{ gap: 1.5 }}>
            <Box sx={tiles}>
              <Tile name={t('live.fps')} value={num(live.now.fps, lang)} />
              <Tile name={t('live.low1')} value={num(live.now.low1, lang)} about={t('live.low1_about')} />
              <Tile name={t('live.frame_time')} value={num(live.now.fps ? 1000 / live.now.fps : null, lang, 1)} unit="ms" />
            </Box>
            {live.counting !== 'off' && (
              <>
                <Panel sx={{ p: 2 }}>
                  <Typography variant="h6" component="h3">{t('live.frame_time')}</Typography>
                  <Typography variant="body2" color="textSecondary" sx={{ mb: 1.5 }}>{t('live.frame_time_about')}</Typography>
                  <LineChart name={t('live.frame_time')} values={times} labels={() => t('live.frame_time')} format={(v) => `${num(v, lang, v < 10 ? 1 : 0)} ms`} />
                </Panel>
                <Panel sx={{ p: 2 }}>
                  <Typography variant="h6" component="h3" sx={{ mb: 1.5 }}>{t('live.fps_chart')}</Typography>
                  <LineChart name={t('live.fps_chart')} values={fps} slots={LIVE_POINTS} labels={ago} format={(v) => num(v, lang)} />
                </Panel>
              </>
            )}
            {live.now.kernel && <Alert severity="info">{t('live.kernel')}</Alert>}
          </Stack>
        </Section>
      ) : <Panel><Empty icon={<SpeedIcon />} title={t('live.waiting')} text={t('live.waiting_about')} /></Panel>}
      <Box sx={tiles}>
        <Tile name={t('live.gpu')} value={r?.gpu == null ? '–' : percent(r.gpu, lang)} about={facts || t('live.missing')} warn={hot} />
        <Tile name={t('live.cpu')} value={r?.cpu == null ? '–' : percent(r.cpu, lang)} about={cpu || t('live.missing')} warn={r?.cpu_held_back ? t('live.held_back') : undefined} />
        <Tile name={t('live.vram')} value={r?.vram_used == null || !r.vram_total ? '–' : percent((r.vram_used / r.vram_total) * 100, lang)} about={r?.vram_used == null ? t('live.missing') : [bytes(r.vram_used, lang), r.vram_game != null && t('live.vram_game', { v: bytes(r.vram_game, lang) })].filter(Boolean).join(' · ')} />
        <Tile name={t('live.ram')} value={r ? percent((r.mem_used / Math.max(1, r.mem_total)) * 100, lang) : '–'} about={r ? bytes(r.mem_used, lang) : undefined} />
        <Tile name={t('live.others')} value={live.others_cpu === null ? '–' : percent(live.others_cpu, lang)} about={t('live.others_about')} />
      </Box>
      {(live.net_game || live.net_others) && (
        <Panel>
          {live.net_game && <Row title={t('live.net_game')} control={<Typography variant="body2">{rate(live.net_game)}</Typography>} />}
          {live.net_others && <Row title={t('live.net_others')} control={<Typography variant="body2">{rate(live.net_others)}</Typography>} />}
        </Panel>
      )}
      <Panel><Toggle title={t('adv_set.overlay')} about={t('adv_set.overlay_about')} checked={settings.booster.overlay} set={(overlay) => void set.booster({ overlay })} /></Panel>
      <Connection />
      {expert && <Typography variant="body2" color="textSecondary">{t('live.rendered')}</Typography>}
    </>
  );
}

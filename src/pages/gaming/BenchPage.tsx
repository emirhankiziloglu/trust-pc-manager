import { useEffect, useRef, useState } from 'react';
import { Alert, Box, Button, Chip, LinearProgress, MenuItem, Stack, TextField, Typography } from '@mui/material';
import CompareIcon from '@mui/icons-material/BalanceRounded';
import { api } from '../../api';
import type { Bench } from '../../api';
import { useApp, useLoad, useWork } from '../../app-context';
import { Empty, Failed, Loading, Panel, Row, Section } from '../../ui';
import { date, percent } from '../../util';
import { CountingAccess } from './LivePage';
import { num, useBooster, useBoosterSettings } from './shared';

const change = (v: number, lang: 'tr' | 'en') => `${v > 0 ? '+' : ''}${percent(v, lang, 1)}`;

function Result({ b }: { b: Bench }) {
  const { t, lang, settings, toast } = useApp();
  const { game } = useBoosterSettings();
  const off = settings.booster.games[b.game.id]?.off;
  const cells = { display: 'grid', gridTemplateColumns: 'minmax(0,1.4fr) repeat(4, minmax(0,1fr))', gap: 1, px: 2, py: 1, alignItems: 'center', typography: 'body2' } as const;
  const color = { better: 'success', worse: 'error', no_difference: 'default', too_few_runs: 'default' } as const;
  return (
    <Panel>
      <Row
        title={b.game.name} about={`${date(b.start, lang, true)} · ${t('bench.rounds', { n: b.runs })}`} badges={<Chip size="small" color={color[b.verdict]} label={t(`verdict.${b.verdict}`)} />}
        control={(b.verdict === 'worse' || (b.verdict === 'no_difference' && !b.capped)) && !off && (
          <Button size="small" variant="outlined" onClick={async () => { if (await game(b.game.id, { off: true })) toast(t('bench.switched_off', { name: b.game.name })); }}>{t('bench.switch_off')}</Button>
        )}
      />
      {b.differences.length > 0 && (
        <Box role="table" aria-label={b.game.name} sx={{ borderTop: 1, borderColor: 'divider', pb: 1 }}>
          <Box role="row" sx={{ ...cells, color: 'text.secondary', typography: 'caption' }}>
            {['', t('bench.without'), t('bench.with'), t('bench.change'), t('bench.spread')].map((h, i) => <Box key={i} role="columnheader" sx={{ textAlign: i ? 'right' : 'left' }}>{h}</Box>)}
          </Box>
          {b.differences.map((d) => {
            const digits = d.metric === 'p99_ms' ? 1 : 0;
            const unit = d.metric === 'p99_ms' ? ' ms' : '';
            return (
              <Box key={d.metric} role="row" sx={cells}>
                <Box role="cell">{t(`metric.${d.metric}`)}</Box>
                <Box role="cell" sx={{ textAlign: 'right' }}>{num(d.before, lang, digits)}{unit}</Box>
                <Box role="cell" sx={{ textAlign: 'right' }}>{num(d.after, lang, digits)}{unit}</Box>
                <Box role="cell" sx={{ textAlign: 'right', fontWeight: 650, color: d.verdict === 'better' ? 'success.main' : d.verdict === 'worse' ? 'error.main' : 'text.secondary' }}>{change(d.change, lang)}</Box>
                <Box role="cell" sx={{ textAlign: 'right', color: 'text.secondary' }}>± {percent(d.spread, lang, 1)}</Box>
              </Box>
            );
          })}
        </Box>
      )}
      {b.capped && b.verdict !== 'better' && <Alert severity="info" sx={{ m: 2, mt: 0 }}>{t('bench.capped')}</Alert>}
    </Panel>
  );
}

export function BenchPage() {
  const { t } = useApp();
  const b = useBooster();
  const { busy, run } = useWork();
  const { data, error, reload } = useLoad(api.sessions);
  const [runs, setRuns] = useState(3);
  const [seconds, setSeconds] = useState(60);
  const [game, setGame] = useState('');
  const live = b.live.at(-1);
  const now = live?.bench;
  const was = useRef(false);
  useEffect(() => {
    if (was.current && !now) { void reload(); void b.reload(); }
    was.current = !!now;
  }, [now, reload, b]);
  const games = live?.games ?? [];
  const chosen = games.find((g) => g.id === game) ?? games[0];
  const total = runs * 2 * (seconds + 10);
  const problem = live?.bench_error;
  const known = problem === 'game_ended' || problem === 'no_frames';
  return (
    <>
      <Typography color="textSecondary" sx={{ maxWidth: '78ch' }}>{t('bench.about')}</Typography>
      <CountingAccess />
      {problem && <Alert severity="warning">{known ? t(`bench.err.${problem}`) : t('bench.err.other', { d: problem })}</Alert>}
      {now ? (
        <Panel sx={{ p: 2.5 }}>
          <Stack sx={{ gap: 1.25 }} role="status">
            <Typography variant="h6" component="h2">{t('bench.round', { run: now.run, runs: now.runs, what: t(now.boosted ? 'bench.with' : 'bench.without') })}</Typography>
            <LinearProgress variant="determinate" value={Math.max(0, 100 - (now.left / Math.max(total, now.left)) * 100)} />
            <Typography color="textSecondary">{t(now.waiting ? 'bench.waiting' : now.settling ? 'bench.settling' : 'bench.measuring')} · {t('bench.left', { n: now.left })}</Typography>
            <Button variant="outlined" loading={!!busy} sx={{ alignSelf: 'flex-start' }} onClick={() => run('stop', async () => { await api.stopBench(); await b.reload(); })}>{t('stop')}</Button>
          </Stack>
        </Panel>
      ) : (
        <Panel>
          <Row title={t('bench.game')} about={games.length ? undefined : t('bench.need_game')} control={games.length > 0 && (
            <TextField select size="small" value={chosen?.id ?? ''} onChange={(e) => setGame(e.target.value)} sx={{ width: 240 }} slotProps={{ htmlInput: { 'aria-label': t('bench.game') } }}>
              {games.map((g) => <MenuItem key={g.id} value={g.id}>{g.name}</MenuItem>)}
            </TextField>
          )} />
          <Row title={t('bench.runs')} control={(
            <TextField select size="small" value={runs} onChange={(e) => setRuns(Number(e.target.value))} sx={{ width: 100 }} slotProps={{ htmlInput: { 'aria-label': t('bench.runs') } }}>
              {[2, 3, 4, 5].map((n) => <MenuItem key={n} value={n}>{n}</MenuItem>)}
            </TextField>
          )} />
          <Row title={t('bench.seconds')} control={(
            <TextField select size="small" value={seconds} onChange={(e) => setSeconds(Number(e.target.value))} sx={{ width: 100 }} slotProps={{ htmlInput: { 'aria-label': t('bench.seconds') } }}>
              {[30, 60, 120, 180].map((n) => <MenuItem key={n} value={n}>{n}</MenuItem>)}
            </TextField>
          )} />
          <Row
            title={t('bench.start')} about={live && live.counting === 'off' && games.length ? t('bench.need_count') : t('bench.takes', { n: Math.ceil(total / 60) })}
            control={<Button variant="contained" disabled={!chosen || live?.counting === 'off'} loading={!!busy} onClick={() => chosen && run('start', () => api.startBench(chosen.id, runs, seconds))}>{t('gb.start_now')}</Button>}
          />
        </Panel>
      )}
      <Section title={t('gb.tab.bench')}>
        {error ? <Failed error={error} retry={reload} /> : !data ? <Loading /> : data.benches.length
          ? <Stack sx={{ gap: 1.5 }}>{data.benches.map((x) => <Result key={x.id} b={x} />)}</Stack>
          : <Panel><Empty icon={<CompareIcon />} title={t('bench.none')} text={t('bench.none_about')} /></Panel>}
      </Section>
    </>
  );
}

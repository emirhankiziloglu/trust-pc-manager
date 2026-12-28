import { useEffect, useMemo, useState } from 'react';
import { Alert, Box, Button, Chip, Dialog, DialogActions, DialogContent, DialogTitle, MenuItem, Stack, TextField, Typography } from '@mui/material';
import HistoryIcon from '@mui/icons-material/TimelineRounded';
import { open as pick, save as saveAs } from '@tauri-apps/plugin-dialog';
import { api } from '../../api';
import type { Opened, Point, Session } from '../../api';
import { useApp, useLoad, useWork } from '../../app-context';
import { DataTable, Empty, Failed, Loading, Panel, Section, SelectionBar, TwoLines } from '../../ui';
import { date, percent } from '../../util';
import { AdviceList, LineChart, Tile, num, tiles } from './shared';

function Details({ id, onClose }: { id: string; onClose: () => void }) {
  const { t, lang, fail } = useApp();
  const [data, setData] = useState<Opened>();
  useEffect(() => { api.session(id).then(setData, (e) => { fail(e); onClose(); }); }, [id, fail, onClose]);
  const s = data?.session;
  const at = (i: number) => {
    const sec = Math.round(data?.points[i]?.at ?? 0);
    return `${Math.floor(sec / 60)}:${String(sec % 60).padStart(2, '0')}`;
  };
  const chart = (name: string, of: (p: Point) => number | null, format: (v: number) => string, max?: number) => {
    const values = data!.points.map(of);
    return values.some((v) => v !== null) && (
      <Box><Typography variant="subtitle2" sx={{ mb: 0.5 }}>{name}</Typography><LineChart name={name} values={values} labels={at} format={format} height={96} max={max} /></Box>
    );
  };
  const ms = (v: number) => `${num(v, lang, v < 10 ? 1 : 0)} ms`;
  const share = (v: number | null) => (v === null ? '–' : percent(v, lang));
  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="md">
      <DialogTitle>{s ? s.game.name : t('loading')}</DialogTitle>
      <DialogContent>
        {!data || !s ? <Loading /> : (
          <Stack sx={{ gap: 2 }}>
            <Typography color="textSecondary">{date(s.start, lang, true)} · {s.method === 'imported' ? t('ses.imported') : s.preset ? `${t('ses.boost')}: ${t(`preset.${s.preset}`)}` : t('gb.off')}</Typography>
            {s.incomplete && <Alert severity="warning">{t('ses.incomplete')}</Alert>}
            <Section title={t('ses.rendered')} action={<Chip size="small" variant="outlined" label={t('ses.measured')} />}>
              <Box sx={tiles}>
                <Tile name={t('metric.avg_fps')} value={num(s.stats.avg_fps, lang, 1)} />
                <Tile name={t('live.low1')} value={num(s.stats.low1, lang, 1)} />
                <Tile name={t('live.low01')} value={num(s.stats.low01, lang, 1)} />
                <Tile name={t('ses.p95')} value={num(s.stats.p95_ms, lang, 1)} unit="ms" />
                <Tile name={t('metric.p99_ms')} value={num(s.stats.p99_ms, lang, 1)} unit="ms" />
                <Tile name={t('ses.stutters')} value={num(s.stats.stutters, lang)} about={`${t('ses.stutter_time')}: ${percent(s.stats.stutter_time, lang, 1)}`} />
              </Box>
            </Section>
            {s.displayed ? (
              <Section title={t('ses.displayed')} action={<Chip size="small" variant="outlined" label={t('ses.measured')} />}>
                <Box sx={tiles}>
                  <Tile name={t('metric.avg_fps')} value={num(s.displayed.avg_fps, lang, 1)} />
                  <Tile name={t('live.low1')} value={num(s.displayed.low1, lang, 1)} />
                  <Tile name={t('metric.p99_ms')} value={num(s.displayed.p99_ms, lang, 1)} unit="ms" />
                </Box>
              </Section>
            ) : <Typography variant="body2" color="textSecondary">{t('ses.displayed_none')}</Typography>}
            {chart('FPS', (p) => p.fps, (v) => num(v, lang))}
            {chart(t('ses.worst'), (p) => p.worst_ms, ms)}
            {chart(t('live.gpu'), (p) => p.gpu, (v) => percent(v, lang), 100)}
            {chart(t('live.cpu'), (p) => p.cpu, (v) => percent(v, lang), 100)}
            {chart(t('live.vram'), (p) => p.vram, (v) => percent(v, lang), 100)}
            {s.method !== 'imported' && (
              <>
                <Section title={t('ses.avg_of')}>
                  <Box sx={tiles}>
                    <Tile name={t('live.gpu')} value={share(s.around.gpu)} about={s.around.gpu_temp === null ? undefined : `${num(s.around.gpu_temp, lang)} °C`} />
                    <Tile name={t('live.cpu')} value={share(s.around.cpu)} about={s.around.cpu_core === null ? undefined : t('live.cpu_core', { v: percent(s.around.cpu_core, lang) })} />
                    <Tile name={t('live.ram')} value={share(s.around.mem)} />
                    <Tile name={t('live.vram')} value={share(s.around.vram)} />
                    <Tile name={t('live.others')} value={share(s.around.others_cpu)} />
                  </Box>
                </Section>
                <Alert severity="info" icon={false}><Chip size="small" variant="outlined" label={t('ses.estimated')} sx={{ mr: 1 }} />{t(`limit.${data.limiter}`)}</Alert>
              </>
            )}
            {data.advice.length > 0 && <AdviceList items={data.advice} games={{}} />}
          </Stack>
        )}
      </DialogContent>
      <DialogActions><Button onClick={onClose}>{t('close')}</Button></DialogActions>
    </Dialog>
  );
}

export function SessionsPage() {
  const { t, lang, ask, toast } = useApp();
  const { data, error, reload } = useLoad(api.sessions);
  const { busy, run } = useWork();
  const [game, setGame] = useState('');
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [open, setOpen] = useState<string | null>(null);
  const games = useMemo(() => [...new Map((data?.sessions ?? []).map((s) => [s.game.id, s.game.name])).entries()], [data]);
  const close = useMemo(() => () => setOpen(null), []);
  if (error) return <Failed error={error} retry={reload} />;
  if (!data) return <Loading />;
  const filter = games.some(([id]) => id === game) ? game : '';
  const rows = data.sessions.filter((s) => !filter || s.game.id === filter);
  const ids = rows.filter((s) => picked.has(s.id)).map((s) => s.id);
  const trend = filter ? [...rows].reverse().filter((s) => !s.bench) : [];
  const load = () => run('import', async () => {
    const path = await pick({ title: t('ses.import_about'), multiple: false, filters: [{ name: 'CSV', extensions: ['csv'] }] });
    if (!path) return;
    const s = await api.importSession(path);
    await reload();
    setOpen(s.id);
  });
  const store = () => run('export', async () => {
    const path = await saveAs({ title: t('ses.export'), defaultPath: 'trust-sessions.csv', filters: [{ name: 'CSV', extensions: ['csv'] }, { name: 'JSON', extensions: ['json'] }] });
    if (!path) return;
    await api.exportSessions(ids, path);
    toast(t('ses.exported'));
  });
  const remove = async () => {
    if (!(await ask({ title: t('ses.delete_ask', { n: ids.length }), text: t('ses.delete_text'), action: t('ses.delete'), danger: true }))) return;
    await run('delete', async () => { await api.removeSessions(ids); setPicked(new Set()); await reload(); });
  };
  const length = (s: Session) => (s.stats.seconds < 90 ? t('ses.seconds', { n: Math.round(s.stats.seconds) }) : t('ses.minutes', { n: Math.round(s.stats.seconds / 60) }));
  const kind = (s: Session) => (s.method === 'imported' ? t('ses.imported') : s.bench ? `${t('ses.bench')}: ${t(s.bench.boosted ? 'bench.with' : 'bench.without')}` : s.preset ? t(`preset.${s.preset}`) : t('off'));
  return (
    <>
      <Stack direction="row" sx={{ gap: 1.5, justifyContent: 'space-between', flexWrap: 'wrap' }}>
        <TextField select size="small" value={filter} onChange={(e) => setGame(e.target.value)} sx={{ width: 260 }} slotProps={{ htmlInput: { 'aria-label': t('ses.game') }, select: { displayEmpty: true } }}>
          <MenuItem value="">{t('all')}</MenuItem>
          {games.map(([id, name]) => <MenuItem key={id} value={id}>{name}</MenuItem>)}
        </TextField>
        <Button variant="outlined" loading={busy === 'import'} title={t('ses.import_about')} onClick={load}>{t('ses.import')}</Button>
      </Stack>
      {Object.entries(data.slower).filter(([id]) => !filter || id === filter).map(([id, v]) => <Alert key={id} severity="warning">{t('ses.slower', { name: games.find((g) => g[0] === id)?.[1] ?? '', v: percent(v, lang) })}</Alert>)}
      {trend.length > 1 && (
        <Panel sx={{ p: 2 }}>
          <Typography variant="h6" component="h2" sx={{ mb: 1.5 }}>{t('ses.trend')}</Typography>
          <LineChart name={t('ses.trend')} values={trend.map((s) => s.stats.avg_fps)} labels={(i) => date(trend[i]?.start ?? 0, lang)} format={(v) => num(v, lang)} height={110} />
        </Panel>
      )}
      <Box sx={{ height: 'max(300px, calc(100vh - 330px))', display: 'flex', flexShrink: 0 }}>
        <DataTable
          label={t('gb.tab.sessions')} rows={rows} id={(s) => s.id} selected={picked} onSelect={setPicked} sort={['when', 'desc']} onOpen={(s) => setOpen(s.id)}
          empty={<Empty icon={<HistoryIcon />} title={t('ses.none')} text={t('ses.none_about')} />}
          cols={[
            { id: 'game', label: t('ses.game'), width: 'minmax(0,1fr)', sort: (s) => s.game.name, render: (s) => <TwoLines title={s.game.name} sub={kind(s)} /> },
            { id: 'when', label: t('ses.when'), width: '150px', sort: (s) => s.start, render: (s) => date(s.start, lang, true) },
            { id: 'len', label: t('ses.length'), width: '70px', end: true, sort: (s) => s.stats.seconds, render: length },
            { id: 'fps', label: t('live.fps'), width: '60px', end: true, sort: (s) => s.stats.avg_fps, render: (s) => num(s.stats.avg_fps, lang) },
            { id: 'low', label: t('live.low1'), width: '100px', end: true, sort: (s) => s.stats.low1 ?? 0, render: (s) => num(s.stats.low1, lang) },
            { id: 'open', label: '', width: '96px', end: true, render: (s) => <Button size="small" onClick={() => setOpen(s.id)}>{t('ses.open')}</Button> },
          ]}
        />
      </Box>
      {ids.length > 0 && (
        <SelectionBar text={t('selected', { n: ids.length })}>
          <Button color="error" disabled={!!busy} onClick={remove}>{t('ses.delete')}</Button>
          <Button variant="contained" loading={busy === 'export'} onClick={store}>{t('ses.export')}</Button>
        </SelectionBar>
      )}
      {open && <Details id={open} onClose={close} />}
    </>
  );
}

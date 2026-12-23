import { useEffect, useRef, useState } from 'react';
import type { PointerEvent } from 'react';
import { Box, IconButton, Stack, Tab, Tabs, Tooltip, Typography } from '@mui/material';
import EndIcon from '@mui/icons-material/CancelOutlined';
import LockIcon from '@mui/icons-material/LockOutlined';
import MonitorIcon from '@mui/icons-material/MonitorHeartRounded';
import { api } from '../api';
import type { Process, Sample } from '../api';
import { useActive, useApp } from '../app-context';
import { DataTable, Empty, Failed, Loading, Page, Panel, Search, TwoLines } from '../ui';
import { bytes, errorText, percent } from '../util';
import { VolumeCard, cards } from './Disk';

const EVERY = 1.5;
const POINTS = 60;

/** One series from 0 to 100 %, newest on the right. */
function Spark({ name, values }: { name: string; values: (number | null)[] }) {
  const { t, lang } = useApp();
  const [hover, setHover] = useState<number | null>(null);
  const x = (i: number) => ((POINTS - values.length + i) / (POINTS - 1)) * 100;
  const y = (v: number) => 40 - (Math.min(100, Math.max(0, v)) / 100) * 38;
  const pts = values.map((v, i) => [x(i), y(v ?? 0)] as const);
  const line = pts.map(([a, b], i) => `${i ? 'L' : 'M'}${a.toFixed(2)} ${b.toFixed(2)}`).join('');
  const move = (e: PointerEvent) => {
    const box = e.currentTarget.getBoundingClientRect();
    const i = Math.round(((e.clientX - box.left) / box.width) * (POINTS - 1)) - (POINTS - values.length);
    setHover(i >= 0 && i < values.length ? i : null);
  };
  const v = hover === null ? null : values[hover];
  return (
    <Box sx={{ position: 'relative', height: 72 }} onPointerMove={move} onPointerLeave={() => setHover(null)}>
      <Box component="svg" role="img" aria-label={t('mon.chart', { name, n: POINTS * EVERY })} viewBox="0 0 100 40" preserveAspectRatio="none" sx={{ width: 1, height: 1, display: 'block', color: 'primary.main', '& path, & line': { vectorEffect: 'non-scaling-stroke' } }}>
        <Box component="line" x1="0" x2="100" y1="2" y2="2" sx={{ stroke: 'currentColor', color: 'divider' }} />
        <Box component="line" x1="0" x2="100" y1="21" y2="21" sx={{ stroke: 'currentColor', color: 'divider' }} />
        <Box component="line" x1="0" x2="100" y1="40" y2="40" sx={{ stroke: 'currentColor', color: 'divider' }} />
        {pts.length > 1 && <path d={`${line}L100 40L${pts[0]![0]} 40Z`} fill="currentColor" opacity={0.12} />}
        {pts.length > 1 && <path d={line} fill="none" stroke="currentColor" strokeWidth={2} strokeLinejoin="round" />}
        {hover !== null && <line x1={x(hover)} x2={x(hover)} y1="0" y2="40" stroke="currentColor" strokeWidth={1} />}
      </Box>
      {hover !== null && v != null && (
        <Box sx={{ position: 'absolute', top: 0, left: `${x(hover)}%`, transform: `translateX(${x(hover) > 60 ? '-104%' : '4%'})`, bgcolor: 'text.primary', color: 'background.paper', borderRadius: 1.5, px: 1, py: 0.25, typography: 'caption', whiteSpace: 'nowrap', pointerEvents: 'none' }}>
          {percent(v, lang)} · {t('mon.ago', { n: Math.round((values.length - 1 - hover) * EVERY) })}
        </Box>
      )}
    </Box>
  );
}

function Meter({ name, value, detail, values }: { name: string; value: number | null; detail: string; values: (number | null)[] }) {
  const { t, lang } = useApp();
  return (
    <Panel sx={{ p: 2 }}>
      <Stack direction="row" sx={{ alignItems: 'baseline', justifyContent: 'space-between', gap: 1 }}>
        <Typography variant="h6" component="h2">{name}</Typography>
        <Typography variant="h5" component="p">{value === null ? '–' : percent(value, lang)}</Typography>
      </Stack>
      <Typography variant="body2" color="textSecondary" noWrap title={detail} sx={{ mb: 1 }}>{value === null ? t('mon.unknown') : detail}</Typography>
      <Spark name={name} values={values} />
    </Panel>
  );
}

export function MonitorPage() {
  const { t, lang, ask, fail } = useApp();
  const active = useActive();
  const [tab, setTab] = useState('live');
  const [samples, setSamples] = useState<Sample[]>([]);
  const [list, setList] = useState<Process[]>();
  const [q, setQ] = useState('');
  const [error, setError] = useState('');
  const [round, setRound] = useState(0);
  const kind = useRef(tab);
  kind.current = tab;

  useEffect(() => {
    if (!active) return;
    let on = true;
    let timer: ReturnType<typeof setTimeout>;
    const tick = async () => {
      try {
        if (!document.hidden) {
          const s = await api.sample();
          const p = kind.current === 'processes' ? await api.processes() : undefined;
          if (!on) return;
          setSamples((all) => [...all.slice(1 - POINTS), s]);
          if (p) setList(p);
        }
        if (on) timer = setTimeout(tick, EVERY * 1000);
      } catch (e) {
        if (on) setError(errorText(e, t));
      }
    };
    void tick();
    return () => { on = false; clearTimeout(timer); };
  }, [active, t, round, tab]);

  const s = samples.at(-1);
  const end = async (p: Process) => {
    if (!(await ask({ title: t('mon.end_ask', { name: p.name }), text: t('mon.end_text'), items: p.path ? [p.path] : undefined, action: t('mon.end'), danger: true }))) return;
    try {
      await api.endProcess(p.pid, p.started);
      setList(await api.processes());
    } catch (e) { fail(e); }
  };
  if (error) return <Page title={t('nav.monitor')} about={t('mon.about')}><Failed error={error} retry={() => { setError(''); setRound(round + 1); }} /></Page>;
  if (!s) return <Page title={t('nav.monitor')} about={t('mon.about')}><Loading /></Page>;
  // The dedicated card, not the one built into the processor.
  const best = [...s.gpus.keys()].sort((a, b) => s.gpus[b]!.vram_total - s.gpus[a]!.vram_total)[0];
  const gpu = best === undefined ? undefined : s.gpus[best];
  const mem = (x: Sample) => (x.mem_total ? (x.mem_used / x.mem_total) * 100 : 0);
  const up = { d: Math.floor(s.uptime / 86400), h: Math.floor(s.uptime / 3600) % 24, m: Math.floor(s.uptime / 60) % 60 };
  return (
    <Page title={t('nav.monitor')} about={t('mon.about')} scroll={tab === 'live'}>
      <Tabs value={tab} onChange={(_, v) => setTab(v)}>
        <Tab value="live" label={t('mon.live')} />
        <Tab value="processes" label={t('mon.processes')} />
      </Tabs>
      {tab === 'live' ? (
        <>
          <Box sx={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(300px, 1fr))', gap: 1.5 }}>
            <Meter name={t('mon.cpu')} value={s.cpu} detail={`${s.cpu_name} · ${(s.cpu_mhz / 1000).toLocaleString(lang, { maximumFractionDigits: 1 })} GHz`} values={samples.map((x) => x.cpu)} />
            <Meter name={t('mon.ram')} value={mem(s)} detail={t('mon.of', { a: bytes(s.mem_used, lang), b: bytes(s.mem_total, lang) })} values={samples.map(mem)} />
            {gpu && best !== undefined && (
              <Meter name={t('mon.gpu')} value={gpu.usage} detail={`${gpu.name}${gpu.vram_used != null ? ` · ${t('mon.of', { a: bytes(gpu.vram_used, lang), b: bytes(gpu.vram_total, lang) })}` : ''}`} values={samples.map((x) => x.gpus[best]?.usage ?? null)} />
            )}
            <Meter name={t('mon.disk')} value={s.disk_active} detail={t('mon.rw', { r: bytes(s.disk_read ?? 0, lang), w: bytes(s.disk_write ?? 0, lang) })} values={samples.map((x) => x.disk_active)} />
          </Box>
          <Stack direction="row" sx={{ gap: 3, color: 'text.secondary', typography: 'body2' }}>
            <span>{t('mon.net', { d: bytes(s.net_down, lang), u: bytes(s.net_up, lang) })}</span>
            <span>{t('mon.uptime', { t: t('mon.time', up) })}</span>
          </Stack>
          <Box sx={cards}>{s.volumes.map((v) => <VolumeCard key={v.mount} v={v} />)}</Box>
        </>
      ) : !list ? <Loading /> : (
        <>
          <Search value={q} onChange={setQ} />
          <DataTable
            label={t('mon.processes')} rows={list.filter((p) => `${p.name} ${p.path ?? ''} ${p.pid}`.toLowerCase().includes(q.toLowerCase()))} id={(p) => `${p.pid}-${p.started}`} sort={['mem', 'desc']}
            empty={<Empty icon={<MonitorIcon />} title={t('no_match')} />}
            cols={[
              { id: 'name', label: t('name'), width: 'minmax(0,1fr)', sort: (p) => p.name, render: (p) => <TwoLines title={p.name} sub={p.path ?? undefined} /> },
              { id: 'pid', label: 'PID', width: '70px', end: true, sort: (p) => p.pid, render: (p) => p.pid },
              { id: 'cpu', label: t('mon.cpu'), width: '80px', end: true, sort: (p) => p.cpu, render: (p) => percent(p.cpu, lang, 1) },
              { id: 'mem', label: t('mon.ram'), width: '90px', end: true, sort: (p) => p.memory, render: (p) => bytes(p.memory, lang) },
              {
                id: 'x', label: '', width: '48px', end: true,
                render: (p) => p.locked
                  ? <Tooltip title={t('mon.locked')}><LockIcon aria-label={t('mon.locked')} sx={{ fontSize: 18, color: 'text.secondary', mr: 1, verticalAlign: 'middle' }} /></Tooltip>
                  : <Tooltip title={t('mon.end')}><IconButton size="small" aria-label={`${t('mon.end')}: ${p.name}`} onClick={() => end(p)}><EndIcon fontSize="small" /></IconButton></Tooltip>,
              },
            ]}
          />
        </>
      )}
    </Page>
  );
}

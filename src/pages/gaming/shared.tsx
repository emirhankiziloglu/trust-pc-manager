import { createContext, useContext, useEffect, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { Box, Button, Chip, Stack, Switch, TextField, Typography } from '@mui/material';
import { api } from '../../api';
import type { Advice, BoosterStatus, Game, GameSettings, Live, Preset, ProfileState, Settings } from '../../api';
import { useApp } from '../../app-context';
import { Panel, Row } from '../../ui';
import type { Lang } from '../../i18n';
import { key } from '../../util';

export const presets: Preset[] = ['balanced', 'competitive', 'maximum', 'open_world', 'streaming', 'battery_saver', 'custom'];
export type TabId = 'home' | 'library' | 'boost' | 'live' | 'background' | 'profiles' | 'bench' | 'sessions' | 'advanced';

export type Booster = {
  now: ProfileState | null;
  status: BoosterStatus | undefined;
  games: Game[] | undefined;
  pictures: Record<string, string>;
  /** Newest last, one per second while the page is open. */
  live: Live[];
  reload: () => Promise<void>;
  open: (tab: TabId) => void;
};
export const BoosterContext = createContext<Booster | null>(null);
export const useBooster = () => useContext(BoosterContext)!;

export const LIVE_POINTS = 120;

/** Asks once a second, one question at a time, and only while somebody can see the answer. */
export function useLive(on: boolean): Live[] {
  const [list, setList] = useState<Live[]>([]);
  useEffect(() => {
    if (!on) return;
    let alive = true;
    let timer: ReturnType<typeof setTimeout>;
    const tick = async () => {
      if (!document.hidden) {
        // A missed second is not worth a message: the next one shows whether it was serious.
        const v = await api.live().catch(() => null);
        if (alive && v) setList((all) => [...all.slice(1 - LIVE_POINTS), v]);
      }
      if (alive) timer = setTimeout(tick, 1000);
    };
    void tick();
    return () => { alive = false; clearTimeout(timer); };
  }, [on]);
  return list;
}

/** Changes one part of the booster settings. */
export function useBoosterSettings() {
  const { settings, save } = useApp();
  const booster = (change: Partial<Settings['booster']>) => save({ booster: { ...settings.booster, ...change } });
  const gaming = (change: Partial<Settings['gaming']>) => save({ gaming: { ...settings.gaming, ...change } });
  const game = (id: string, change: Partial<GameSettings>) => booster({ games: { ...settings.booster.games, [id]: { ...gameSettings(settings, id), ...change } } });
  return { booster, gaming, game };
}

export const gameSettings = (s: Settings, id: string): GameSettings =>
  s.booster.games[id] ?? { off: false, preset: null, wish: { screen: null, make_main: false, mode: null, hdr: null, sound: null } };

export const num = (v: number | null | undefined, lang: Lang, digits = 0) =>
  v == null ? '–' : v.toLocaleString(lang, { minimumFractionDigits: digits, maximumFractionDigits: digits });

export function Toggle({ title, about, checked, set, disabled }: { title: string; about?: ReactNode; checked: boolean; set: (on: boolean) => void; disabled?: boolean }) {
  return <Row title={title} about={about} control={<Switch checked={checked} disabled={disabled} onChange={(e) => set(e.target.checked)} slotProps={{ input: { 'aria-label': title } }} />} />;
}

/** A number that matters, with what it means below it. */
export function Tile({ name, value, unit, about, warn }: { name: string; value: string; unit?: string; about?: string; warn?: string }) {
  return (
    <Panel sx={{ px: 2, py: 1.5 }}>
      <Typography variant="body2" color="textSecondary" noWrap title={name}>{name}</Typography>
      <Stack direction="row" sx={{ alignItems: 'baseline', gap: 0.5 }}>
        <Typography variant="h5" component="p">{value}</Typography>
        {unit && value !== '–' && <Typography variant="body2" color="textSecondary">{unit}</Typography>}
      </Stack>
      <Typography variant="caption" component="p" noWrap title={warn ?? about} sx={{ color: warn ? 'warning.main' : 'text.secondary', minHeight: 17 }}>{warn ?? about}</Typography>
    </Panel>
  );
}
export const tiles = { display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(146px, 1fr))', gap: 1.5 };

export function ExeList({ label, value, onChange }: { label: string; value: string[]; onChange: (v: string[]) => void }) {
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
        <TextField value={text} onChange={(e) => setText(e.target.value)} placeholder={t('game.exe')} error={!!text && !ok} helperText={text && !ok ? t('game.exe_bad') : undefined} slotProps={{ htmlInput: { 'aria-label': label } }} sx={{ width: 280 }} />
        <Button type="submit" variant="outlined" disabled={!ok}>{t('add')}</Button>
      </Stack>
    </Stack>
  );
}

export function AdviceList({ items, games, action }: { items: Advice[]; games: Record<string, string>; action?: (a: Advice) => ReactNode }) {
  const { t, lang } = useApp();
  return (
    <Panel>
      {items.map((a, i) => (
        <Row
          key={`${a.id}-${a.game}-${i}`} title={t(key(`adv.${a.id}`))}
          badges={a.screen || (a.game && games[a.game]) ? <Chip size="small" label={a.screen ?? games[a.game!]} /> : undefined}
          about={(
            <Box component="span" sx={{ display: 'block', '& > span': { display: 'block' } }}>
              <span>{t(key(`adv.${a.id}.why`), { v: num(a.value, lang, Math.abs(a.value) < 10 && a.value % 1 ? 1 : 0) })}</span>
              <span><b>{t('gb.gain')}:</b> {t(key(`adv.${a.id}.gain`))}</span>
              <span><b>{t('gb.risk')}:</b> {t(key(`adv.${a.id}.risk`))}</span>
            </Box>
          )}
          control={action?.(a)}
        />
      ))}
    </Panel>
  );
}

/** One line over time with its scale, a table-free summary for screen readers and the value under the pointer. */
export function LineChart({ name, values, labels, format, height = 140, max, slots = values.length, guide }: {
  name: string; values: (number | null)[]; labels: (i: number) => string; format: (v: number) => string; height?: number; max?: number;
  /** Room for this many points; fewer points sit on the right. */
  slots?: number;
  guide?: { at: number; label: string };
}) {
  const [hover, setHover] = useState<number | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const known = values.filter((v): v is number => v !== null);
  const top = max ?? Math.max(1, ...known, guide?.at ?? 0) * 1.1;
  const n = Math.max(slots, 2);
  const x = (i: number) => ((n - values.length + i) / (n - 1)) * 100;
  const y = (v: number) => 100 - (Math.min(v, top) / top) * 98;
  let d = '';
  values.forEach((v, i) => { if (v !== null) d += `${i && values[i - 1] !== null ? 'L' : 'M'}${x(i).toFixed(2)} ${y(v).toFixed(2)}`; });
  const v = hover === null ? null : values[hover];
  return (
    <Stack direction="row" sx={{ gap: 1 }}>
      <Stack aria-hidden sx={{ justifyContent: 'space-between', alignItems: 'flex-end', typography: 'caption', color: 'text.secondary', minWidth: 44, height }}>
        <span>{format(top)}</span><span>{format(top / 2)}</span><span>{format(0)}</span>
      </Stack>
      <Box
        ref={box} sx={{ position: 'relative', flex: 1, minWidth: 0, height }} onPointerLeave={() => setHover(null)}
        onPointerMove={(e) => {
          const b = box.current!.getBoundingClientRect();
          const i = Math.round(((e.clientX - b.left) / b.width) * (n - 1)) - (n - values.length);
          setHover(i >= 0 && i < values.length ? i : null);
        }}
      >
        <Box component="svg" role="img" aria-label={`${name}: ${known.length ? `${format(Math.min(...known))} – ${format(Math.max(...known))}` : '–'}`} viewBox="0 0 100 100" preserveAspectRatio="none" sx={{ width: 1, height: 1, display: 'block', color: 'primary.main', '& path, & line': { vectorEffect: 'non-scaling-stroke' } }}>
          {[2, 51, 100].map((h) => <Box key={h} component="line" x1="0" x2="100" y1={h} y2={h} sx={{ stroke: 'currentColor', color: 'divider' }} />)}
          {guide && <Box component="line" x1="0" x2="100" y1={y(guide.at)} y2={y(guide.at)} strokeDasharray="4 4" sx={{ stroke: 'currentColor', color: 'text.secondary' }} />}
          <path d={d} fill="none" stroke="currentColor" strokeWidth={2} strokeLinejoin="round" strokeLinecap="round" />
          {hover !== null && <line x1={x(hover)} x2={x(hover)} y1="0" y2="100" stroke="currentColor" strokeWidth={1} opacity={0.6} />}
        </Box>
        {guide && <Typography variant="caption" color="textSecondary" sx={{ position: 'absolute', left: 4, top: `calc(${y(guide.at)}% - 18px)`, pointerEvents: 'none' }}>{guide.label}</Typography>}
        {hover !== null && v != null && (
          <Box sx={{ position: 'absolute', top: 0, left: `${x(hover)}%`, transform: `translateX(${x(hover) > 60 ? 'calc(-100% - 6px)' : '6px'})`, bgcolor: 'text.primary', color: 'background.paper', borderRadius: 1.5, px: 1, py: 0.25, typography: 'caption', whiteSpace: 'nowrap', pointerEvents: 'none' }}>
            {format(v)} · {labels(hover)}
          </Box>
        )}
      </Box>
    </Stack>
  );
}

import { memo, useLayoutEffect, useMemo, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import {
  Alert, Box, Button, Checkbox, CircularProgress, IconButton, InputAdornment, LinearProgress, Stack, TextField, Tooltip, Typography,
} from '@mui/material';
import type { SxProps, Theme } from '@mui/material/styles';
import ArrowDownward from '@mui/icons-material/ArrowDownwardRounded';
import ArrowUpward from '@mui/icons-material/ArrowUpwardRounded';
import FolderOpen from '@mui/icons-material/FolderOpenRounded';
import SearchIcon from '@mui/icons-material/SearchRounded';
import Shield from '@mui/icons-material/AdminPanelSettingsOutlined';
import { open } from '@tauri-apps/plugin-dialog';
import { api } from './api';
import { useApp, useProgress } from './app-context';
import { bytes } from './util';

export function Page({ title, about, actions, children, scroll }: { title: string; about: string; actions?: ReactNode; children: ReactNode; scroll?: boolean }) {
  return (
    <Stack sx={{ height: 1, p: 3, pb: scroll ? 0 : 3, gap: 2 }}>
      <Stack direction="row" sx={{ gap: 2, alignItems: 'flex-start', justifyContent: 'space-between' }}>
        <Box sx={{ minWidth: 0 }}>
          <Typography variant="h4" component="h1">{title}</Typography>
          <Typography color="textSecondary" sx={{ mt: 0.5, maxWidth: '72ch' }}>{about}</Typography>
        </Box>
        {actions && <Stack direction="row" sx={{ gap: 1, flexShrink: 0 }}>{actions}</Stack>}
      </Stack>
      <Stack sx={{ flex: 1, minHeight: 0, gap: 2, ...(scroll && { overflowY: 'auto', mx: -3, px: 3, pb: 3 }) }}>{children}</Stack>
    </Stack>
  );
}

export function Section({ title, about, action, children }: { title: string; about?: string; action?: ReactNode; children: ReactNode }) {
  return (
    <Box component="section">
      <Stack direction="row" sx={{ alignItems: 'center', justifyContent: 'space-between', mb: 1, gap: 2 }}>
        <Box>
          <Typography variant="h6" component="h2">{title}</Typography>
          {about && <Typography variant="body2" color="textSecondary">{about}</Typography>}
        </Box>
        {action}
      </Stack>
      {children}
    </Box>
  );
}

export const Panel = ({ children, sx }: { children: ReactNode; sx?: SxProps<Theme> }) => (
  <Box sx={[{ bgcolor: 'background.paper', border: 1, borderColor: 'divider', borderRadius: 4, overflow: 'hidden' }, ...(Array.isArray(sx) ? sx : [sx])]}>{children}</Box>
);

/** One line of a settings-like list. */
export function Row({ title, about, control, lead, badges }: { title: ReactNode; about?: ReactNode; control?: ReactNode; lead?: ReactNode; badges?: ReactNode }) {
  return (
    <Stack direction="row" sx={{ alignItems: 'center', gap: 1.5, px: 2, py: 1.25, minHeight: 56, '&:not(:last-of-type)': { borderBottom: 1, borderColor: 'divider' } }}>
      {lead}
      <Box sx={{ flex: 1, minWidth: 0 }}>
        <Stack direction="row" sx={{ alignItems: 'center', gap: 0.75, flexWrap: 'wrap' }}>
          <Typography variant="subtitle2" component="span">{title}</Typography>
          {badges}
        </Stack>
        {about && <Typography variant="body2" color="textSecondary">{about}</Typography>}
      </Box>
      {control && <Stack direction="row" sx={{ alignItems: 'center', gap: 1, flexShrink: 0 }}>{control}</Stack>}
    </Stack>
  );
}

export function AdminMark() {
  const { t } = useApp();
  return (
    <Tooltip title={t('admin')}>
      <Shield aria-label={t('admin')} sx={{ fontSize: 17, color: 'text.secondary', verticalAlign: 'middle' }} />
    </Tooltip>
  );
}

export function Empty({ icon, title, text, action }: { icon: ReactNode; title: string; text?: string; action?: ReactNode }) {
  return (
    <Stack sx={{ alignItems: 'center', justifyContent: 'center', textAlign: 'center', flex: 1, gap: 1, p: 4, '& > svg': { fontSize: 44, color: 'primary.main', mb: 0.5 } }}>
      {icon}
      <Typography variant="h6" component="p">{title}</Typography>
      {text && <Typography color="textSecondary" sx={{ maxWidth: '52ch' }}>{text}</Typography>}
      {action && <Box sx={{ mt: 1.5 }}>{action}</Box>}
    </Stack>
  );
}

export function Loading() {
  const { t } = useApp();
  return <Stack sx={{ flex: 1, alignItems: 'center', justifyContent: 'center', p: 4 }}><CircularProgress size={32} aria-label={t('loading')} /></Stack>;
}

export function Failed({ error, retry }: { error: string; retry: () => void }) {
  const { t } = useApp();
  return <Alert severity="error" className="selectable" action={<Button size="small" color="inherit" onClick={retry}>{t('retry')}</Button>}>{error}</Alert>;
}

/** Progress of a running job, with a stop button that really stops it. */
export function Working({ job, title, text, detail }: { job: string; title: string; text?: string; detail?: (message: string) => string }) {
  const { t, lang } = useApp();
  const p = useProgress(job, true);
  const [stopping, setStopping] = useState(false);
  const facts = [p?.items ? t('files', { n: p.items }) : '', p?.bytes ? bytes(p.bytes, lang) : ''].filter(Boolean).join(' · ');
  const message = p?.message ? (detail ? detail(p.message) : p.message) : text;
  return (
    <Stack role="status" sx={{ flex: 1, alignItems: 'center', justifyContent: 'center', gap: 1.5, p: 4 }}>
      <Typography variant="h6" component="p">{title}</Typography>
      <LinearProgress sx={{ width: 'min(420px, 100%)' }} variant={p?.percent != null ? 'determinate' : 'indeterminate'} value={p?.percent ?? undefined} />
      <Typography color="textSecondary" sx={{ minHeight: 21 }}>{facts}</Typography>
      <Typography variant="body2" color="textSecondary" noWrap sx={{ maxWidth: 'min(560px, 100%)', minHeight: 19 }}>{message}</Typography>
      <Button variant="outlined" disabled={stopping} onClick={() => { setStopping(true); void api.cancel(job); }}>{t('stop')}</Button>
    </Stack>
  );
}

export function Search({ value, onChange, label }: { value: string; onChange: (v: string) => void; label?: string }) {
  const { t } = useApp();
  const text = label ?? t('search');
  return (
    <TextField
      type="search" value={value} onChange={(e) => onChange(e.target.value)} placeholder={text} sx={{ width: 260 }}
      slotProps={{ htmlInput: { 'aria-label': text }, input: { sx: { borderRadius: 5 }, startAdornment: <InputAdornment position="start"><SearchIcon fontSize="small" /></InputAdornment> } }}
    />
  );
}

export function Reveal({ path }: { path: string }) {
  const { t, fail } = useApp();
  return (
    <Tooltip title={t('reveal')}>
      <IconButton size="small" aria-label={t('reveal')} onClick={() => api.reveal(path).catch(fail)}><FolderOpen fontSize="small" /></IconButton>
    </Tooltip>
  );
}

export async function pickFolder(title: string): Promise<string | null> {
  return open({ directory: true, multiple: false, title });
}

/** Share of a whole. The number always stands next to it. */
export const Bar = ({ share, danger }: { share: number; danger?: boolean }) => (
  <Box aria-hidden sx={{ width: 1, height: 6, borderRadius: 1, bgcolor: 'divider', overflow: 'hidden' }}>
    <Box sx={{ width: `${Math.min(100, Math.max(share * 100, share > 0 ? 1 : 0))}%`, height: 1, borderRadius: 1, bgcolor: danger ? 'error.main' : 'primary.main', transition: 'width .4s' }} />
  </Box>
);

export type Col<R> = {
  id: string;
  label: string;
  /** CSS grid track, e.g. `minmax(0,2fr)` or `110px`. */
  width: string;
  render: (row: R) => ReactNode;
  sort?: (row: R) => number | string;
  end?: boolean;
};

type TableProps<R> = {
  label: string;
  rows: R[];
  cols: Col<R>[];
  id: (row: R) => string;
  selected?: ReadonlySet<string>;
  onSelect?: (next: Set<string>) => void;
  selectable?: (row: R) => boolean;
  sort?: [string, 'asc' | 'desc'];
  empty?: ReactNode;
  height?: number;
  onOpen?: (row: R) => void;
};

/** Sortable table that only draws the rows on screen. */
function TableInner<R>({ label, rows, cols, id, selected, onSelect, selectable = () => true, sort: first, empty, height = 52, onOpen }: TableProps<R>) {
  const { t, lang } = useApp();
  const box = useRef<HTMLDivElement>(null);
  const [view, setView] = useState({ top: 0, height: 600 });
  const [sort, setSort] = useState(first);
  useLayoutEffect(() => {
    const el = box.current!;
    const update = () => setView({ top: el.scrollTop, height: el.clientHeight });
    const watch = new ResizeObserver(update);
    watch.observe(el);
    el.addEventListener('scroll', update, { passive: true });
    return () => { watch.disconnect(); el.removeEventListener('scroll', update); };
  }, []);

  const by = cols.find((c) => c.id === sort?.[0])?.sort;
  const sorted = useMemo(() => {
    if (!by) return rows;
    const order = new Intl.Collator(lang, { numeric: true });
    const dir = sort?.[1] === 'desc' ? -1 : 1;
    return [...rows].sort((a, b) => {
      const [x, y] = [by(a), by(b)];
      return dir * (typeof x === 'string' ? order.compare(x, y as string) : x - (y as number));
    });
    // `cols` is rebuilt on every render; only the chosen column matters.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [rows, sort, lang]);

  const from = Math.max(0, Math.floor(view.top / height) - 4);
  const to = Math.min(sorted.length, Math.ceil((view.top + view.height) / height) + 4);
  const grid = { display: 'grid', gridTemplateColumns: `${selected ? '44px ' : ''}${cols.map((c) => c.width).join(' ')}`, alignItems: 'center', columnGap: 1.5, px: 1.5 };
  const can = rows.filter(selectable);
  const chosen = selected ? can.filter((r) => selected.has(id(r))).length : 0;

  return (
    <Panel sx={{ flex: 1, minHeight: 180, display: 'flex' }}>
      <Box ref={box} role="table" aria-label={label} aria-rowcount={rows.length + 1} sx={{ overflowY: 'auto', flex: 1, position: 'relative', display: 'flex', flexDirection: 'column' }}>
        <Box role="row" aria-rowindex={1} sx={{ ...grid, position: 'sticky', top: 0, zIndex: 1, minHeight: 40, bgcolor: 'background.muted', borderBottom: 1, borderColor: 'divider' }}>
          {selected && (
            <Box role="columnheader">
              <Checkbox
                disabled={!can.length} checked={chosen > 0 && chosen === can.length} indeterminate={chosen > 0 && chosen < can.length}
                onChange={() => onSelect?.(new Set(chosen === can.length ? [] : can.map(id)))} slotProps={{ input: { 'aria-label': t('select_all') } }}
              />
            </Box>
          )}
          {cols.map((c) => {
            const on = sort?.[0] === c.id;
            const Icon = sort?.[1] === 'desc' ? ArrowDownward : ArrowUpward;
            return (
              <Box key={c.id} role="columnheader" aria-sort={on ? (sort?.[1] === 'desc' ? 'descending' : 'ascending') : undefined} sx={{ textAlign: c.end ? 'right' : 'left', minWidth: 0 }}>
                {c.sort ? (
                  <Box
                    component="button" type="button" onClick={() => setSort([c.id, on && sort?.[1] === 'asc' ? 'desc' : on ? 'asc' : typeof c.sort!(rows[0] as R) === 'number' ? 'desc' : 'asc'])}
                    disabled={!rows.length}
                    sx={{ all: 'unset', display: 'inline-flex', alignItems: 'center', gap: 0.5, cursor: 'pointer', typography: 'caption', fontWeight: 600, color: on ? 'text.primary' : 'text.secondary', borderRadius: 1, '&:hover': { color: 'text.primary' }, '&:focus-visible': { outline: '2px solid', outlineColor: 'primary.main' } }}
                  >
                    {c.label}{on && <Icon sx={{ fontSize: 14 }} />}
                  </Box>
                ) : (
                  <Typography variant="caption" color="textSecondary" sx={{ fontWeight: 600 }}>{c.label}</Typography>
                )}
              </Box>
            );
          })}
        </Box>
        {!sorted.length && empty}
        {sorted.length > 0 && (
          <Box role="rowgroup" sx={{ height: sorted.length * height, position: 'relative', flexShrink: 0 }}>
            {sorted.slice(from, to).map((r, i) => {
              const k = id(r);
              return (
                <Box
                  key={k} role="row" aria-rowindex={from + i + 2} aria-selected={selected ? selected.has(k) : undefined} onDoubleClick={onOpen && (() => onOpen(r))}
                  sx={{ ...grid, position: 'absolute', insetInline: 0, top: (from + i) * height, height, borderBottom: 1, borderColor: 'divider', bgcolor: selected?.has(k) ? 'action.selected' : undefined, '&:hover': { bgcolor: 'action.hover' } }}
                >
                  {selected && (
                    <Box role="cell">
                      <Checkbox
                        disabled={!selectable(r)} checked={selected.has(k)} slotProps={{ input: { 'aria-label': k } }}
                        onChange={(e) => { const n = new Set(selected); if (e.target.checked) n.add(k); else n.delete(k); onSelect?.(n); }}
                      />
                    </Box>
                  )}
                  {cols.map((c) => <Box key={c.id} role="cell" sx={{ minWidth: 0, textAlign: c.end ? 'right' : 'left', typography: 'body2' }}>{c.render(r)}</Box>)}
                </Box>
              );
            })}
          </Box>
        )}
      </Box>
    </Panel>
  );
}
export const DataTable = memo(TableInner) as unknown as typeof TableInner;

/** Two lines in a table cell: name and a muted detail, each cut with a full tooltip. */
export const TwoLines = ({ title, sub, mark }: { title: string; sub?: string; mark?: ReactNode }) => (
  <Box sx={{ minWidth: 0 }}>
    <Stack direction="row" sx={{ alignItems: 'center', gap: 0.75 }}>
      <Typography variant="subtitle2" component="span" noWrap title={title}>{title}</Typography>
      {mark}
    </Stack>
    {sub && <Typography variant="caption" color="textSecondary" component="div" noWrap title={sub}>{sub}</Typography>}
  </Box>
);

/** Icon of a program; `fallback` or its first letter while loading and when it has none. */
export const AppIcon = ({ src, name, size = 32, fallback }: { src?: string; name: string; size?: number; fallback?: ReactNode }) => src ? (
  <Box component="img" src={src} alt="" draggable={false} sx={{ width: size, height: size, flexShrink: 0, objectFit: 'contain', borderRadius: 1 }} />
) : (
  <Box aria-hidden sx={{ width: size, height: size, flexShrink: 0, borderRadius: 2, display: 'grid', placeItems: 'center', bgcolor: 'tonal.main', color: 'tonal.text', fontWeight: 650, fontSize: size * 0.45 }}>
    {fallback ?? (name.match(/[\p{L}\p{N}]/u)?.[0] ?? '?').toUpperCase()}
  </Box>
);

/** Bottom bar for what is selected: the one main action of a list. */
export const SelectionBar = ({ text, children }: { text: string; children: ReactNode }) => (
  <Stack direction="row" sx={{ alignItems: 'center', justifyContent: 'space-between', gap: 2 }}>
    <Typography color="textSecondary" aria-live="polite">{text}</Typography>
    <Stack direction="row" sx={{ gap: 1 }}>{children}</Stack>
  </Stack>
);

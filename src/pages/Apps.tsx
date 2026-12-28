import { useEffect, useState } from 'react';
import { Box, Button, Checkbox, Chip, Dialog, DialogActions, DialogContent, DialogTitle, LinearProgress, Stack, ToggleButton, ToggleButtonGroup, Typography, useMediaQuery } from '@mui/material';
import AppsIcon from '@mui/icons-material/AppsRounded';
import { api } from '../api';
import type { Leftover, Program } from '../api';
import { useApp, useLoad, useWork } from '../app-context';
import { AdminMark, AppIcon, DataTable, Empty, Failed, Loading, Page, Panel, Reveal, Row, Search, TwoLines } from '../ui';
import type { Col } from '../ui';
import type { Lang } from '../i18n';
import { bytes, date, fold, toggled } from '../util';

/** Installers write the date as 20260131. */
const day = (d: string, lang: Lang) => /^\d{8}$/.test(d) ? date(new Date(+d.slice(0, 4), +d.slice(4, 6) - 1, +d.slice(6)).getTime(), lang) : d || '–';

const titled = { display: 'flex', alignItems: 'center', gap: 1.5 };

type Kind = 'all' | 'desktop' | 'store';

export function Apps() {
  const { t, lang, expert, ask, toast } = useApp();
  const { data, error, reload } = useLoad(api.programs);
  const { busy, run } = useWork();
  // In a small window the name matters more than version and date.
  const roomy = useMediaQuery('(min-width:1080px)');
  const medium = useMediaQuery('(min-width:960px)');
  const [q, setQ] = useState('');
  const [kind, setKind] = useState<Kind>('all');
  const [icons, setIcons] = useState<Record<string, string>>({});
  const [target, setTarget] = useState<Program>();
  const [left, setLeft] = useState<{ app: Program; icon?: string; items: Leftover[] }>();
  const [picked, setPicked] = useState<ReadonlySet<string>>(new Set());

  // The list shows at once; the icons follow. Without them the letters simply stay.
  useEffect(() => {
    if (!data) return;
    let stale = false;
    api.programIcons(data.map((p) => p.id)).then((i) => { if (!stale) setIcons(i); }, () => {});
    return () => { stale = true; };
  }, [data]);

  const uninstall = async (p: Program) => {
    if (!(await ask({ title: t('apps.ask', { name: p.name }), text: t('apps.ask_text'), items: p.location ? [p.location] : undefined, action: t('apps.uninstall'), danger: true }))) return;
    setTarget(p);
    await run('uninstall', async () => {
      const r = await api.uninstall(p.id);
      await reload();
      if (r.untouched) {
        const open = await ask({ title: t('apps.untouched', { name: p.name }), text: t('apps.untouched_text'), items: [r.untouched], action: t('apps.untouched_open') });
        if (open) await api.reveal(r.untouched);
      } else if (!r.removed) toast(t('apps.kept', { name: p.name }), 'info');
      else if (!r.leftovers.length) toast(t('apps.gone', { name: p.name }));
      else {
        setPicked(new Set(r.leftovers.filter((l) => l.sure).map((l) => l.path)));
        setLeft({ app: p, icon: icons[p.id], items: r.leftovers });
      }
    });
  };
  const clean = () => run('leftovers', async () => {
    const r = await api.removeLeftovers([...picked]);
    toast(`${t('apps.left_done', { n: picked.size - r.not_run.length })}${r.not_run.length ? ` ${t('problems', { n: r.not_run.length })}` : ''}`, r.not_run.length ? 'info' : 'success');
    setLeft(undefined);
  });
  const words = fold(q).split(/\s+/).filter(Boolean);
  const found = data?.filter((p) => { const text = fold(`${p.name} ${p.publisher}`); return words.every((w) => text.includes(w)); }) ?? [];
  const count = { all: found.length, desktop: found.filter((p) => !p.store).length, store: found.filter((p) => p.store).length };
  const rows = kind === 'all' ? found : found.filter((p) => p.store === (kind === 'store'));
  const total = rows.reduce((n, p) => n + p.size, 0);
  const cols: Col<Program>[] = [
    { id: 'name', label: t('name'), width: 'minmax(0,1.4fr)', sort: (p) => p.name, render: (p) => (
      <Stack direction="row" sx={{ alignItems: 'center', gap: 1.5 }}>
        <AppIcon src={icons[p.id]} name={p.name} />
        <TwoLines title={p.name} sub={p.publisher} mark={kind === 'all' && p.store && <Chip size="small" label={t('apps.store')} />} />
      </Stack>
    ) },
    ...(expert && roomy ? [{ id: 'ver', label: t('apps.version'), width: '130px', render: (p: Program) => <Typography variant="body2" noWrap title={p.version}>{p.version || '–'}</Typography> }] : []),
    ...(medium ? [{ id: 'date', label: t('apps.installed'), width: '110px', sort: (p: Program) => p.installed, render: (p: Program) => day(p.installed, lang) }] : []),
    { id: 'size', label: t('size'), width: '90px', end: true, sort: (p) => p.size, render: (p) => (p.size ? bytes(p.size, lang) : '–') },
    { id: 'x', label: '', width: '136px', end: true, render: (p) => (
      <Stack direction="row" sx={{ alignItems: 'center', justifyContent: 'flex-end', gap: 0.5 }}>
        {p.location && !p.store && <Reveal path={p.location} />}
        <Button size="small" disabled={busy !== null} aria-label={t('apps.uninstall_name', { name: p.name })} onClick={() => uninstall(p)}>{t('apps.uninstall')}</Button>
      </Stack>
    ) },
  ];
  return (
    <Page title={t('nav.apps')} about={t('apps.about')}>
      {error ? <Failed error={error} retry={reload} /> : !data ? <Loading /> : (
        <>
          <Stack direction="row" sx={{ alignItems: 'center', gap: 1.5 }}>
            <Search value={q} onChange={setQ} label={t('apps.search')} />
            <ToggleButtonGroup exclusive size="small" value={kind} onChange={(_, k: Kind | null) => k && setKind(k)} aria-label={t('apps.filter')}>
              {(['all', 'desktop', 'store'] as const).map((k) => (
                <ToggleButton key={k} value={k}>
                  {t(`apps.${k}`)}<Box component="span" sx={{ ml: 0.75, fontWeight: 400 }}>{count[k].toLocaleString(lang)}</Box>
                </ToggleButton>
              ))}
            </ToggleButtonGroup>
            {medium && total > 0 && <Typography color="textSecondary" noWrap sx={{ ml: 'auto' }}>{t('apps.total', { size: bytes(total, lang) })}</Typography>}
          </Stack>
          <DataTable label={t('nav.apps')} rows={rows} id={(p) => p.id} cols={cols} sort={['name', 'asc']} height={56} empty={
            !data.length ? <Empty icon={<AppsIcon />} title={t('apps.empty')} /> : (
              <Empty
                icon={<AppsIcon />} title={q.trim() ? t('apps.no_match', { q: q.trim() }) : t('apps.empty')}
                action={<Button variant="outlined" onClick={() => { setQ(''); setKind('all'); }}>{t('apps.show_all')}</Button>}
              />
            )
          } />
        </>
      )}
      <Dialog open={!!busy && busy !== 'leftovers'} maxWidth="xs" fullWidth>
        <DialogTitle sx={titled}>{target && <AppIcon src={icons[target.id]} name={target.name} />}{t('apps.running', { name: target?.name ?? '' })}</DialogTitle>
        <DialogContent><Typography color="textSecondary" sx={{ mb: 2 }}>{t('apps.running_text')}</Typography><LinearProgress /></DialogContent>
        <DialogActions><Button onClick={() => api.cancel('uninstall')}>{t('stop')}</Button></DialogActions>
      </Dialog>
      <Dialog open={!!left} maxWidth="md" fullWidth>
        <DialogTitle sx={titled}>{left && <AppIcon src={left.icon} name={left.app.name} />}{t('apps.left', { name: left?.app.name ?? '' })}</DialogTitle>
        <DialogContent>
          <Typography color="textSecondary" sx={{ mb: 1.5 }}>{t('apps.left_text')}</Typography>
          <Panel>
            {left?.items.map((l) => (
              <Row
                key={l.path} title={<span className="selectable" style={{ wordBreak: 'break-all', fontWeight: 400 }}>{l.path}</span>}
                lead={<Checkbox checked={picked.has(l.path)} onChange={(e) => setPicked(toggled(picked, l.path, e.target.checked))} slotProps={{ input: { 'aria-label': l.path } }} />}
                badges={<>{l.admin && <AdminMark />}{!l.sure && <Chip size="small" color="warning" variant="outlined" label={t('apps.left_maybe')} />}</>}
                control={<Typography variant="body2">{l.registry ? t('apps.left_key') : bytes(l.size, lang)}</Typography>}
              />
            ))}
          </Panel>
        </DialogContent>
        <DialogActions>
          <Button disabled={!!busy} onClick={() => setLeft(undefined)}>{t('apps.left_skip')}</Button>
          <Button variant="contained" disabled={!!busy || !picked.size} onClick={clean}>{t('apps.left_run')}</Button>
        </DialogActions>
      </Dialog>
    </Page>
  );
}

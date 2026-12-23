import { useState } from 'react';
import { Button, Checkbox, Chip, Dialog, DialogActions, DialogContent, DialogTitle, LinearProgress, Stack, Typography } from '@mui/material';
import AppsIcon from '@mui/icons-material/AppsRounded';
import { api } from '../api';
import type { Leftover, Program } from '../api';
import { useApp, useLoad, useWork } from '../app-context';
import { AdminMark, DataTable, Empty, Failed, Loading, Page, Panel, Row, Search, TwoLines } from '../ui';
import type { Col } from '../ui';
import type { Lang } from '../i18n';
import { bytes, date, toggled } from '../util';

/** Installers write the date as 20260131. */
const day = (d: string, lang: Lang) => /^\d{8}$/.test(d) ? date(new Date(+d.slice(0, 4), +d.slice(4, 6) - 1, +d.slice(6)).getTime(), lang) : d || '–';

export function Apps() {
  const { t, lang, expert, ask, toast } = useApp();
  const { data, error, reload } = useLoad(api.programs);
  const { busy, run } = useWork();
  const [q, setQ] = useState('');
  const [left, setLeft] = useState<{ app: string; items: Leftover[] }>();
  const [picked, setPicked] = useState<ReadonlySet<string>>(new Set());

  const uninstall = async (p: Program) => {
    if (!(await ask({ title: t('apps.ask', { name: p.name }), text: t('apps.ask_text'), items: p.location ? [p.location] : undefined, action: t('apps.uninstall'), danger: true }))) return;
    await run(p.name, async () => {
      const r = await api.uninstall(p.id);
      await reload();
      if (!r.removed) toast(t('apps.kept', { name: p.name }), 'info');
      else if (!r.leftovers.length) toast(t('apps.gone', { name: p.name }));
      else {
        setPicked(new Set(r.leftovers.filter((l) => l.sure).map((l) => l.path)));
        setLeft({ app: p.name, items: r.leftovers });
      }
    });
  };
  const clean = () => run('leftovers', async () => {
    const r = await api.removeLeftovers([...picked]);
    toast(`${t('apps.left_done', { n: picked.size - r.not_run.length })}${r.not_run.length ? ` ${t('problems', { n: r.not_run.length })}` : ''}`, r.not_run.length ? 'info' : 'success');
    setLeft(undefined);
  });
  const rows = data?.filter((p) => `${p.name} ${p.publisher}`.toLowerCase().includes(q.toLowerCase())) ?? [];
  const cols: Col<Program>[] = [
    { id: 'name', label: t('name'), width: 'minmax(0,1.4fr)', sort: (p) => p.name, render: (p) => <TwoLines title={p.name} sub={p.publisher} mark={p.store && <Chip size="small" label={t('apps.store')} />} /> },
    ...(expert ? [{ id: 'ver', label: t('apps.version'), width: '130px', render: (p: Program) => <Typography variant="body2" noWrap title={p.version}>{p.version || '–'}</Typography> }] : []),
    { id: 'date', label: t('apps.installed'), width: '110px', sort: (p) => p.installed, render: (p) => day(p.installed, lang) },
    { id: 'size', label: t('size'), width: '90px', end: true, sort: (p) => p.size, render: (p) => (p.size ? bytes(p.size, lang) : '–') },
    { id: 'x', label: '', width: '110px', end: true, render: (p) => <Button size="small" disabled={busy !== null} onClick={() => uninstall(p)}>{t('apps.uninstall')}</Button> },
  ];
  return (
    <Page title={t('nav.apps')} about={t('apps.about')}>
      {error ? <Failed error={error} retry={reload} /> : !data ? <Loading /> : (
        <>
          <Stack direction="row" sx={{ alignItems: 'center', justifyContent: 'space-between' }}>
            <Search value={q} onChange={setQ} />
            <Typography color="textSecondary">{rows.length.toLocaleString(lang)}</Typography>
          </Stack>
          <DataTable label={t('nav.apps')} rows={rows} id={(p) => p.id} cols={cols} sort={['name', 'asc']} empty={<Empty icon={<AppsIcon />} title={t(q ? 'no_match' : 'apps.empty')} />} />
        </>
      )}
      <Dialog open={!!busy && busy !== 'leftovers'} maxWidth="xs" fullWidth>
        <DialogTitle>{t('apps.running', { name: busy ?? '' })}</DialogTitle>
        <DialogContent><Typography color="textSecondary" sx={{ mb: 2 }}>{t('apps.running_text')}</Typography><LinearProgress /></DialogContent>
        <DialogActions><Button onClick={() => api.cancel('uninstall')}>{t('stop')}</Button></DialogActions>
      </Dialog>
      <Dialog open={!!left} maxWidth="md" fullWidth>
        <DialogTitle>{t('apps.left', { name: left?.app ?? '' })}</DialogTitle>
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

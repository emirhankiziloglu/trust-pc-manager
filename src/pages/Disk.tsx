import { useState } from 'react';
import { Alert, Box, Breadcrumbs, Button, ButtonBase, Link, Stack, Tab, Tabs, Typography } from '@mui/material';
import FileIcon from '@mui/icons-material/InsertDriveFileOutlined';
import FolderIcon from '@mui/icons-material/FolderRounded';
import { api } from '../api';
import type { DiskReport, View, Volume } from '../api';
import { useApp, useLoad, useWork } from '../app-context';
import { Bar, DataTable, Failed, Loading, Page, Reveal, Section, SelectionBar, TwoLines, Working, pickFolder } from '../ui';
import { bytes, crumbs, date, percent } from '../util';

export function VolumeCard({ v, onClick }: { v: Volume; onClick?: () => void }) {
  const { t, lang } = useApp();
  const used = v.total ? 1 - v.free / v.total : 0;
  return (
    <Box {...(onClick && { component: ButtonBase, onClick })} sx={{ display: 'block', textAlign: 'left', p: 2, border: 1, borderColor: 'divider', borderRadius: 4, bgcolor: 'background.paper', ...(onClick && { '&:hover': { bgcolor: 'action.hover' } }) }}>
      <Typography variant="subtitle2" noWrap>{`${v.label || t('disk.local')} (${v.mount.replace('\\', '')})`}</Typography>
      <Typography variant="body2" color="textSecondary" sx={{ mb: 1 }}>{t('disk.free', { a: bytes(v.free, lang), b: bytes(v.total, lang) })}</Typography>
      <Bar share={used} danger={used > 0.9} />
    </Box>
  );
}
export const cards = { display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(220px, 1fr))', gap: 1.5 };

export function Disk() {
  const { t, lang, ask, toast } = useApp();
  const volumes = useLoad(api.volumes);
  const { busy, run } = useWork();
  const [report, setReport] = useState<DiskReport>();
  const [view, setView] = useState<View>();
  const [tab, setTab] = useState('folders');
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set());

  const analyze = (root: string | null) => root && run('scan', async () => {
    const r = await api.analyze(root);
    setReport(r); setView(r.view); setTab('folders'); setSelected(new Set());
  });
  const open = (path: string) => run('', async () => setView(await api.diskView(path)));

  if (busy === 'scan') return <Page title={t('nav.disk')} about={t('disk.about')}><Working job="disk" title={t('disk.scanning')} /></Page>;
  if (!report || !view) {
    return (
      <Page title={t('nav.disk')} about={t('disk.about')} scroll>
        <Section title={t('disk.pick')} action={<Button variant="outlined" onClick={async () => analyze(await pickFolder(t('disk.pick')))}>{t('disk.other')}</Button>}>
          {volumes.error ? <Failed error={volumes.error} retry={volumes.reload} />
            : !volumes.data ? <Loading />
            : <Box sx={cards}>{volumes.data.map((v) => <VolumeCard key={v.mount} v={v} onClick={() => analyze(v.mount)} />)}</Box>}
        </Section>
      </Page>
    );
  }

  const chosen = report.largest.filter((f) => selected.has(f.path));
  const size = chosen.reduce((n, f) => n + f.size, 0);
  const recycle = async () => {
    if (!(await ask({ title: t('disk.recycle_ask', { n: chosen.length }), text: t('disk.recycle_text', { size: bytes(size, lang) }), items: chosen.map((f) => f.path), action: t('disk.recycle') }))) return;
    await run('', async () => {
      const r = await api.recycleLarge(chosen.map((f) => f.path));
      const gone = new Set(r.recycled);
      const fresh = await api.diskView(view.path);
      setReport({ ...report, largest: report.largest.filter((f) => !gone.has(f.path)) });
      setView(fresh); setSelected(new Set());
      toast(`${t('disk.recycled', { n: gone.size })}${r.not_run.length ? ` ${t('problems', { n: r.not_run.length })}` : ''}`, r.not_run.length ? 'info' : 'success');
    });
  };
  const total = report.types.reduce((n, x) => n + x.size, 0);
  const share = (part: number, all: number) => (
    <Stack direction="row" sx={{ alignItems: 'center', gap: 1 }}>
      <Bar share={all ? part / all : 0} />
      <Typography variant="caption" sx={{ width: 44, textAlign: 'right', flexShrink: 0 }}>{percent(all ? (part / all) * 100 : 0, lang)}</Typography>
    </Stack>
  );
  const path = crumbs(report.view.path, view.path);

  return (
    <Page title={t('nav.disk')} about={t('disk.about')} actions={<Button variant="outlined" onClick={() => setReport(undefined)}>{t('disk.new')}</Button>}>
      <Tabs value={tab} onChange={(_, v) => setTab(v)}>
        <Tab value="folders" label={t('disk.folders')} />
        <Tab value="largest" label={t('disk.largest')} />
        <Tab value="types" label={t('disk.types')} />
      </Tabs>
      {tab === 'folders' && (
        <>
          <Stack direction="row" sx={{ alignItems: 'center', justifyContent: 'space-between', gap: 2 }}>
            <Breadcrumbs maxItems={5}>
              {path.map((c, i) => i === path.length - 1
                ? <Typography key={c.path} variant="subtitle2">{c.name}</Typography>
                : <Link key={c.path} component="button" type="button" underline="hover" onClick={() => open(c.path)}>{c.name}</Link>)}
            </Breadcrumbs>
            <Typography color="textSecondary" sx={{ flexShrink: 0 }}>{bytes(view.size, lang)} · {t('files', { n: view.files })}</Typography>
          </Stack>
          <DataTable
            key={view.path} label={t('disk.folders')} rows={view.children} id={(c) => c.path} sort={['size', 'desc']} onOpen={(c) => c.dir && open(c.path)} height={44}
            cols={[
              {
                id: 'name', label: t('name'), width: 'minmax(0,2fr)', sort: (c) => c.name, render: (c) => (
                  <Stack direction="row" sx={{ alignItems: 'center', gap: 1 }}>
                    {c.dir ? <FolderIcon sx={{ fontSize: 20, color: 'primary.main' }} /> : <FileIcon sx={{ fontSize: 20, color: 'text.secondary' }} />}
                    {c.dir ? <Link component="button" type="button" color="inherit" underline="hover" noWrap title={c.name} onClick={() => open(c.path)}>{c.name}</Link> : <Typography variant="body2" noWrap title={c.name}>{c.name}</Typography>}
                  </Stack>
                ),
              },
              { id: 'share', label: t('disk.share'), width: 'minmax(120px,1fr)', render: (c) => share(c.size, view.size) },
              { id: 'files', label: t('disk.count'), width: '100px', end: true, sort: (c) => c.files, render: (c) => c.files.toLocaleString(lang) },
              { id: 'size', label: t('size'), width: '90px', end: true, sort: (c) => c.size, render: (c) => bytes(c.size, lang) },
              { id: 'x', label: '', width: '40px', render: (c) => <Reveal path={c.path} /> },
            ]}
          />
        </>
      )}
      {tab === 'largest' && (
        <>
          <DataTable
            label={t('disk.largest')} rows={report.largest} id={(f) => f.path} selected={selected} onSelect={setSelected} sort={['size', 'desc']}
            cols={[
              { id: 'name', label: t('name'), width: 'minmax(0,1fr)', sort: (f) => f.path.split('\\').at(-1) ?? '', render: (f) => <TwoLines title={f.path.split('\\').at(-1) ?? f.path} sub={f.path} /> },
              { id: 'mod', label: t('disk.modified'), width: '130px', sort: (f) => f.modified, render: (f) => date(f.modified, lang) },
              { id: 'size', label: t('size'), width: '90px', end: true, sort: (f) => f.size, render: (f) => bytes(f.size, lang) },
              { id: 'x', label: '', width: '40px', render: (f) => <Reveal path={f.path} /> },
            ]}
          />
          <SelectionBar text={`${t('selected', { n: selected.size })}${size ? ` · ${bytes(size, lang)}` : ''}`}>
            <Button variant="contained" disabled={!selected.size || busy !== null} onClick={recycle}>{t('disk.recycle')}</Button>
          </SelectionBar>
        </>
      )}
      {tab === 'types' && (
        <DataTable
          label={t('disk.types')} rows={report.types} id={(x) => x.ext} sort={['size', 'desc']} height={40}
          cols={[
            { id: 'ext', label: t('disk.type'), width: '160px', sort: (x) => x.ext, render: (x) => (x.ext ? `.${x.ext}` : t('disk.no_ext')) },
            { id: 'share', label: t('disk.share'), width: 'minmax(120px,1fr)', render: (x) => share(x.size, total) },
            { id: 'files', label: t('disk.count'), width: '110px', end: true, sort: (x) => x.files, render: (x) => x.files.toLocaleString(lang) },
            { id: 'size', label: t('size'), width: '90px', end: true, sort: (x) => x.size, render: (x) => bytes(x.size, lang) },
          ]}
        />
      )}
      {report.denied > 0 && <Alert severity="info">{t('disk.denied', { n: report.denied })}</Alert>}
    </Page>
  );
}

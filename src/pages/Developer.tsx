import { useState } from 'react';
import { Button, Tab, Tabs, Typography } from '@mui/material';
import CodeIcon from '@mui/icons-material/CodeRounded';
import CheckIcon from '@mui/icons-material/CheckCircleRounded';
import { api } from '../api';
import type { Artifact, Rule } from '../api';
import { useApp, useWork } from '../app-context';
import { DataTable, Empty, Page, Reveal, SelectionBar, TwoLines, Working, pickFolder } from '../ui';
import { bytes, date } from '../util';
import { CleanerBody, CleanerButtons, useCleaner } from './Cleaner';

const mine = (r: Rule) => r.group === 'developer';

export function Developer() {
  const { t } = useApp();
  const c = useCleaner(mine);
  const [tab, setTab] = useState('caches');
  const projects = useProjects();
  return (
    <Page title={t('nav.dev')} about={t('dev.about')} scroll={tab === 'caches'} actions={tab === 'caches' ? <CleanerButtons c={c} /> : projects.actions}>
      <Tabs value={tab} onChange={(_, v) => setTab(v)}>
        <Tab value="caches" label={t('dev.caches')} />
        <Tab value="projects" label={t('dev.projects')} />
      </Tabs>
      {tab === 'caches' ? <CleanerBody c={c} /> : projects.body}
    </Page>
  );
}

function useProjects() {
  const { t, lang, ask, toast } = useApp();
  const { busy, run } = useWork();
  const [items, setItems] = useState<Artifact[]>();
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set());
  const scan = async () => {
    const root = await pickFolder(t('dev.pick'));
    if (root) await run('scan', async () => { setItems(await api.devScan(root)); setSelected(new Set()); });
  };
  const chosen = items?.filter((i) => selected.has(i.path)) ?? [];
  const size = chosen.reduce((n, i) => n + i.size, 0);
  const remove = async () => {
    if (!(await ask({ title: t('dev.ask', { n: chosen.length }), text: t('dev.ask_text', { size: bytes(size, lang) }), items: chosen.map((i) => i.path), action: t('clean.run', { size: bytes(size, lang) }), danger: true }))) return;
    await run('remove', async () => {
      const r = await api.devRemove(chosen.map((i) => i.path));
      const failed = new Set(r.not_run.map(([p]) => p));
      setItems(items?.filter((i) => !selected.has(i.path) || failed.has(i.path)));
      setSelected(new Set());
      toast(`${t('clean.done', { size: bytes(r.bytes, lang), n: r.files })}${failed.size ? ` ${t('problems', { n: failed.size })}` : ''}`, failed.size ? 'info' : 'success');
    });
  };
  const pick = <Button variant={items ? 'outlined' : 'contained'} disabled={!!busy} onClick={scan}>{t('pick_folder')}</Button>;
  const body = busy ? <Working key={busy} job="dev" title={t(busy === 'scan' ? 'dev.scanning' : 'clean.cleaning')} />
    : !items ? <Empty icon={<CodeIcon />} title={t('dev.pick')} text={t('dev.pick_text')} action={pick} />
    : !items.length ? <Empty icon={<CheckIcon />} title={t('dev.none')} text={t('dev.pick_text')} />
    : (
      <>
        <DataTable
          label={t('dev.projects')} rows={items} id={(i) => i.path} selected={selected} onSelect={setSelected} sort={['size', 'desc']}
          cols={[
            { id: 'path', label: t('path'), width: 'minmax(0,1fr)', sort: (i) => i.path, render: (i) => <TwoLines title={i.path.split('\\').at(-2) ?? i.path} sub={i.path} /> },
            { id: 'kind', label: t('disk.type'), width: '120px', sort: (i) => i.kind, render: (i) => i.kind },
            { id: 'used', label: t('dev.used'), width: '130px', sort: (i) => i.used, render: (i) => date(i.used, lang) },
            { id: 'size', label: t('size'), width: '90px', end: true, sort: (i) => i.size, render: (i) => bytes(i.size, lang) },
            { id: 'x', label: '', width: '40px', render: (i) => <Reveal path={i.path} /> },
          ]}
        />
        <SelectionBar text={t('selected', { n: selected.size })}>
          <Button variant="contained" color="error" disabled={!selected.size} onClick={remove}>{t('clean.run', { size: bytes(size, lang) })}</Button>
        </SelectionBar>
      </>
    );
  return { body, actions: items && !busy ? pick : <Typography /> };
}

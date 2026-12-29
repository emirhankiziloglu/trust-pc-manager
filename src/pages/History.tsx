import { useState } from 'react';
import { Button, Chip } from '@mui/material';
import HistoryIcon from '@mui/icons-material/HistoryRounded';
import { api } from '../api';
import type { Entry } from '../api';
import { useApp, useLoad, useWork } from '../app-context';
import { DataTable, Empty, Failed, Loading, Page, Search, TwoLines } from '../ui';
import { isKey } from '../i18n';
import { bytes, date, key, reasonText } from '../util';

export function History() {
  const { t, lang, ask, toast } = useApp();
  const { data, error, reload } = useLoad(async () => {
    const [entries, rules] = await Promise.all([api.history(), api.rules()]);
    return { entries, names: new Map(rules.map((r) => [r.id, r.name])) };
  });
  const { busy, run } = useWork();
  const [q, setQ] = useState('');

  const target = (e: Entry) => {
    const lookup = { privacy: 'tweak.', preference: 'tweak.', gaming: 'profile.', repair: 'tool.' }[e.kind];
    if (lookup && isKey(lookup + e.target)) return t(key(lookup + e.target));
    if (e.kind === 'clean' || e.kind === 'scheduled' || e.kind === 'dev_clean') return e.target.split(', ').map((id) => data?.names.get(id)?.[lang] ?? id).join(', ');
    return e.target;
  };
  const detail = (e: Entry) => {
    if (e.kind !== 'clean' && e.kind !== 'scheduled') return '';
    return e.detail.map((d) => { const [id = '', why = ''] = d.split(/: (.*)/s); return `${data?.names.get(id)?.[lang] ?? id}: ${reasonText(why, t)}`; }).join(' · ');
  };
  const undo = (e: Entry) => run(e.id, async () => {
    const r = await api.undo(e.id);
    toast(r.failed.length ? t('his.undo_failed', { n: r.failed.length }) : t('his.undone'), r.failed.length ? 'info' : 'success');
    await reload();
  });
  const clear = async () => {
    if (await ask({ title: t('his.clear_ask'), text: t('his.clear_text'), action: t('his.clear'), danger: true })) await run('clear', async () => { await api.clearHistory(); await reload(); });
  };
  const rows = data?.entries.filter((e) => `${t(key(`kind.${e.kind}`))} ${target(e)}`.toLowerCase().includes(q.toLowerCase())) ?? [];
  return (
    <Page title={t('nav.history')} about={t('his.about')} actions={!!data?.entries.length && <Button variant="outlined" disabled={!!busy} onClick={clear}>{t('his.clear')}</Button>}>
      {error ? <Failed error={error} retry={reload} /> : !data ? <Loading /> : !data.entries.length ? <Empty icon={<HistoryIcon />} title={t('his.empty')} text={t('his.empty_text')} /> : (
        <>
          <Search value={q} onChange={setQ} />
          <DataTable
            label={t('nav.history')} rows={rows} id={(e) => e.id} sort={['when', 'desc']} height={56} empty={<Empty icon={<HistoryIcon />} title={t('no_match')} />}
            cols={[
              { id: 'what', label: t('his.what'), width: 'minmax(0,1fr)', sort: (e) => t(key(`kind.${e.kind}`)), render: (e) => <TwoLines title={t(key(`kind.${e.kind}`))} sub={[target(e), detail(e)].filter(Boolean).join(' · ')} /> },
              { id: 'when', label: t('his.when'), width: '160px', sort: (e) => e.time, render: (e) => date(e.time, lang, true) },
              { id: 'size', label: t('size'), width: '80px', end: true, sort: (e) => e.bytes, render: (e) => (e.bytes ? bytes(e.bytes, lang) : '–') },
              { id: 'state', label: t('his.result'), width: '110px', sort: (e) => e.status, render: (e) => <Chip size="small" variant="outlined" color={e.status === 'failed' ? 'error' : e.status === 'partial' ? 'warning' : 'default'} label={t(`state.${e.status}`)} /> },
              { id: 'x', label: '', width: '90px', end: true, render: (e) => e.undo && e.status !== 'undone' && <Button size="small" disabled={busy !== null} onClick={() => undo(e)}>{t('undo')}</Button> },
            ]}
          />
        </>
      )}
    </Page>
  );
}

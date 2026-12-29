import { useState } from 'react';
import { Alert, Box, Button, Checkbox, Chip, FormControlLabel, Typography } from '@mui/material';
import { api } from '../api';
import type { CatalogApp } from '../api';
import { useApp, useLoad } from '../app-context';
import { Failed, Loading, Page, Panel, Search, Section, SelectionBar, Working } from '../ui';
import { cancelled, errorText, fold, key, toggled } from '../util';

export function Install() {
  const { t } = useApp();
  const { data, error, reload } = useLoad(api.catalog);
  // The list does not wait for winget, which needs a few seconds.
  const installed = useLoad(api.catalogInstalled);
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set());
  const [q, setQ] = useState('');
  const [at, setAt] = useState<{ name: string; i: number; n: number }>();
  const [result, setResult] = useState<{ done: number; failed: string[] }>();

  const here = new Set(installed.data);
  const todo = data?.filter((a) => selected.has(a.id) && !here.has(a.id)) ?? [];
  const install = async () => {
    const failed: string[] = [];
    const done: string[] = [];
    setResult(undefined);
    for (const [i, a] of todo.entries()) {
      setAt({ name: a.name, i: i + 1, n: todo.length });
      try {
        await api.installApp(a.id);
        done.push(a.id);
      } catch (e) {
        if (cancelled(e)) break;
        failed.push(`${a.name}: ${errorText(e, t)}`);
      }
    }
    setAt(undefined);
    installed.setData((old) => [...(old ?? []), ...done]);
    setSelected(new Set());
    setResult({ done: done.length, failed });
  };
  const line = (a: CatalogApp) => (
    <Box key={a.id} sx={{ display: 'flex', alignItems: 'center', minWidth: 0, pr: 1 }}>
      <FormControlLabel
        title={a.id} disabled={here.has(a.id)} sx={{ flex: 1, minWidth: 0, m: 0, '& .MuiFormControlLabel-label': { overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' } }}
        control={<Checkbox checked={here.has(a.id) || selected.has(a.id)} onChange={() => setSelected((old) => toggled(old, a.id))} />} label={a.name}
      />
      {here.has(a.id) && <Chip size="small" variant="outlined" label={t('ins.installed')} />}
    </Box>
  );
  const shown = data?.filter((a) => fold(a.name).includes(fold(q))) ?? [];
  if (at) return <Page title={t('nav.install')} about={t('ins.about')}><Working key={at.i} job="install" title={t('ins.running', at)} /></Page>;
  return (
    <Page title={t('nav.install')} about={t('ins.about')} actions={<Search value={q} onChange={setQ} />}>
      {result && (result.done > 0 || result.failed.length > 0) && (
        <Alert severity={result.failed.length ? 'warning' : 'success'} sx={{ maxHeight: 180, overflowY: 'auto', flexShrink: 0 }}>
          {result.done > 0 && <Typography>{t('ins.done', { n: result.done })}</Typography>}
          {result.failed.length > 0 && <Typography>{t('ins.failed', { n: result.failed.length })}</Typography>}
          {result.failed.map((f) => <Typography key={f} variant="body2" className="selectable">{f}</Typography>)}
        </Alert>
      )}
      {installed.error && <Alert severity="info" sx={{ flexShrink: 0 }}>{t('ins.unknown', { why: installed.error })}</Alert>}
      {error ? <Failed error={error} retry={reload} /> : !data ? <Loading /> : (
        <>
          <Box sx={{ flex: 1, minHeight: 0, overflowY: 'auto', display: 'flex', flexDirection: 'column', gap: 2 }}>
            {!shown.length && <Typography color="textSecondary">{t('no_match')}</Typography>}
            {[...new Set(shown.map((a) => a.group))].map((g) => (
              <Section key={g} title={t(key(`ins.${g}`))}>
                <Panel sx={{ p: 1, display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(250px, 1fr))' }}>
                  {shown.filter((a) => a.group === g).map(line)}
                </Panel>
              </Section>
            ))}
          </Box>
          <SelectionBar text={todo.length ? t('ins.terms') : t('selected', { n: 0 })}>
            <Button variant="contained" disabled={!todo.length} onClick={install}>{t('ins.run', { n: todo.length })}</Button>
          </SelectionBar>
        </>
      )}
    </Page>
  );
}

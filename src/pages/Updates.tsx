import { useState } from 'react';
import { Alert, Button, Stack, Typography } from '@mui/material';
import CheckIcon from '@mui/icons-material/CheckCircleRounded';
import UpdateIcon from '@mui/icons-material/SystemUpdateAltRounded';
import { api } from '../api';
import type { Update } from '../api';
import { useApp } from '../app-context';
import { AppIcon, DataTable, Empty, Page, SelectionBar, TwoLines, Working } from '../ui';
import { cancelled, errorText } from '../util';

export function Updates() {
  const { t, fail } = useApp();
  const [list, setList] = useState<Update[]>();
  const [icons, setIcons] = useState<Record<string, string>>({});
  const [checking, setChecking] = useState(false);
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set());
  const [at, setAt] = useState<{ name: string; i: number; n: number }>();
  const [result, setResult] = useState<{ done: number; failed: string[] }>();

  const check = async () => {
    setChecking(true);
    try {
      const found = await api.updates();
      setList(found);
      // The list does not wait for the icons; without them the letters stay.
      api.iconsByName(found.map((u) => u.name)).then(setIcons, () => {});
      setSelected(new Set());
      setResult(undefined);
    } catch (e) { fail(e); } finally { setChecking(false); }
  };
  const update = async () => {
    const todo = list?.filter((u) => selected.has(u.id)) ?? [];
    const failed: string[] = [];
    const done = new Set<string>();
    for (const [i, u] of todo.entries()) {
      setAt({ name: u.name, i: i + 1, n: todo.length });
      try {
        await api.updateApp(u.id, u.name);
        done.add(u.id);
      } catch (e) {
        if (cancelled(e)) break;
        failed.push(`${u.name}: ${errorText(e, t)}`);
      }
    }
    setAt(undefined);
    setList((all) => all?.filter((u) => !done.has(u.id)));
    setSelected(new Set());
    setResult({ done: done.size, failed });
  };
  const button = <Button variant={list ? 'outlined' : 'contained'} disabled={checking || !!at} onClick={check}>{t('upd.check')}</Button>;
  return (
    <Page title={t('nav.updates')} about={t('upd.about')} actions={list && button}>
      {result && (result.done > 0 || result.failed.length > 0) && !at && (
        <Alert severity={result.failed.length ? 'warning' : 'success'} sx={{ maxHeight: 180, overflowY: 'auto' }}>
          {result.done > 0 && <Typography>{t('upd.done', { n: result.done })}</Typography>}
          {result.failed.length > 0 && <Typography>{t('upd.failed', { n: result.failed.length })}</Typography>}
          {result.failed.map((f) => <Typography key={f} variant="body2" className="selectable">{f}</Typography>)}
        </Alert>
      )}
      {at ? <Working key={at.i} job="upgrade" title={t('upd.running', at)} />
        : checking ? <Working job="updates" title={t('upd.checking')} detail={() => ''} />
        : !list ? <Empty icon={<UpdateIcon />} title={t('upd.check')} text={t('upd.about')} action={button} />
        : !list.length ? <Empty icon={<CheckIcon />} title={t('upd.empty')} />
        : (
          <>
            <DataTable
              label={t('nav.updates')} rows={list} id={(u) => u.id} selected={selected} onSelect={setSelected} sort={['name', 'asc']} height={56}
              cols={[
                { id: 'name', label: t('name'), width: 'minmax(0,1fr)', sort: (u) => u.name, render: (u) => (
                  <Stack direction="row" sx={{ alignItems: 'center', gap: 1.5 }}>
                    <AppIcon src={icons[u.name]} name={u.name} />
                    <TwoLines title={u.name} sub={u.id} />
                  </Stack>
                ) },
                { id: 'cur', label: t('upd.current'), width: 'minmax(90px,0.35fr)', render: (u) => <Typography variant="body2" color="textSecondary" noWrap title={u.current}>{u.current}</Typography> },
                { id: 'new', label: t('upd.available'), width: 'minmax(90px,0.35fr)', render: (u) => <Typography variant="subtitle2" noWrap title={u.available}>{u.available}</Typography> },
              ]}
            />
            <SelectionBar text={selected.size ? t('upd.close') : t('selected', { n: 0 })}>
              <Button variant="contained" disabled={!selected.size} onClick={update}>{t('upd.run', { n: selected.size })}</Button>
            </SelectionBar>
          </>
        )}
    </Page>
  );
}

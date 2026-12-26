import { useEffect, useState } from 'react';
import { Chip, Stack, Switch, Typography } from '@mui/material';
import StartupIcon from '@mui/icons-material/RocketLaunchRounded';
import { api } from '../api';
import type { StartupItem } from '../api';
import { useApp, useLoad, useWork } from '../app-context';
import { AdminMark, AppIcon, DataTable, Empty, Failed, Loading, Page, Reveal, Search, TwoLines } from '../ui';
import type { Col } from '../ui';
import { fold, key } from '../util';

export function Startup() {
  const { t, expert } = useApp();
  const { data, setData, error, reload } = useLoad(api.startup);
  const { busy, run } = useWork();
  const [q, setQ] = useState('');
  const [icons, setIcons] = useState<Record<string, string>>({});
  // Once per load, not after every switch: turning an entry off does not change its icon.
  const loaded = !!data;
  useEffect(() => {
    if (loaded) api.startupIcons().then(setIcons, () => {});
  }, [loaded]);
  const set = (item: StartupItem, enabled: boolean) => run(item.id, async () => {
    await api.setStartup(item.id, enabled);
    setData((all) => all?.map((x) => (x.id === item.id ? { ...x, enabled } : x)));
  });
  const rows = data?.filter((x) => fold(`${x.name} ${x.command}`).includes(fold(q.trim()))) ?? [];
  const cols: Col<StartupItem>[] = [
    {
      id: 'name', label: t('name'), width: 'minmax(0,1fr)', sort: (x) => x.name,
      render: (x) => (
        <Stack direction="row" sx={{ alignItems: 'center', gap: 1.5 }}>
          <AppIcon src={icons[x.id]} name={x.name} />
          <TwoLines title={x.name} sub={expert ? x.command : x.exe ?? x.command} mark={<>{x.admin && <AdminMark />}{x.missing && <Chip size="small" color="warning" variant="outlined" label={t('startup.missing')} />}</>} />
        </Stack>
      ),
    },
    ...(expert ? [{ id: 'source', label: t('startup.source'), width: '190px', sort: (x: StartupItem) => x.source, render: (x: StartupItem) => t(key(`source.${x.source}`)) }] : []),
    { id: 'x', label: '', width: '40px', render: (x) => x.exe && !x.missing && <Reveal path={x.exe} /> },
    { id: 'on', label: t('status'), width: '70px', sort: (x) => Number(x.enabled), render: (x) => <Switch size="small" checked={x.enabled} disabled={busy !== null} onChange={(e) => set(x, e.target.checked)} slotProps={{ input: { 'aria-label': x.name } }} /> },
  ];
  return (
    <Page title={t('nav.startup')} about={t('startup.about')}>
      {error ? <Failed error={error} retry={reload} /> : !data ? <Loading /> : !data.length ? <Empty icon={<StartupIcon />} title={t('startup.empty')} /> : (
        <>
          <Stack direction="row" sx={{ alignItems: 'center', justifyContent: 'space-between' }}>
            <Search value={q} onChange={setQ} />
            <Typography color="textSecondary">{t('find.startup.good', { n: data.filter((x) => x.enabled).length })}</Typography>
          </Stack>
          <DataTable label={t('nav.startup')} rows={rows} id={(x) => x.id} cols={cols} sort={['on', 'desc']} height={56} empty={<Empty icon={<StartupIcon />} title={t('no_match')} />} />
        </>
      )}
    </Page>
  );
}

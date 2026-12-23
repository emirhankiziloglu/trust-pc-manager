import { useState } from 'react';
import { Box, Button, Chip, MenuItem, Select, Stack, ToggleButton, ToggleButtonGroup, Tooltip, Typography } from '@mui/material';
import LockIcon from '@mui/icons-material/LockOutlined';
import ServicesIcon from '@mui/icons-material/SettingsSuggestRounded';
import { api } from '../api';
import type { Service, StartType } from '../api';
import { useApp, useLoad, useWork } from '../app-context';
import { AdminMark, DataTable, Empty, Failed, Loading, Page, Search, TwoLines } from '../ui';

const types: StartType[] = ['auto', 'auto_delayed', 'manual', 'disabled'];

export function Services() {
  const { t, ask } = useApp();
  const { data, error, reload } = useLoad(api.services);
  const { busy, run } = useWork();
  const [q, setQ] = useState('');
  const [show, setShow] = useState<'other' | 'running' | 'all'>('other');
  const change = (s: Service, work: () => Promise<void>) => run(s.name, async () => { await work(); await reload(); });
  const toggle = async (s: Service) => {
    if (s.running && !(await ask({ title: t('services.stop_ask', { name: s.display }), text: t('services.stop_text'), action: t('services.stop') }))) return;
    await change(s, () => api.runService(s.name, !s.running));
  };
  const rows = data?.filter((s) => (show === 'all' || (show === 'running' ? s.running : !s.windows)) && `${s.display} ${s.name} ${s.description}`.toLowerCase().includes(q.toLowerCase())) ?? [];
  return (
    <Page title={t('nav.services')} about={t('services.about')}>
      {error ? <Failed error={error} retry={reload} /> : !data ? <Loading /> : (
        <>
          <Stack direction="row" sx={{ alignItems: 'center', gap: 2 }}>
            <Search value={q} onChange={setQ} />
            <ToggleButtonGroup exclusive size="small" color="primary" value={show} onChange={(_, v) => v && setShow(v)} aria-label={t('status')}>
              <ToggleButton value="other">{t('services.other')}</ToggleButton>
              <ToggleButton value="running">{t('services.running')}</ToggleButton>
              <ToggleButton value="all">{t('all')}</ToggleButton>
            </ToggleButtonGroup>
            <Typography color="textSecondary" sx={{ ml: 'auto' }}><AdminMark /> {t('admin')}</Typography>
          </Stack>
          <DataTable
            label={t('nav.services')} rows={rows} id={(s) => s.name} sort={['name', 'asc']} height={56} empty={<Empty icon={<ServicesIcon />} title={t('no_match')} />}
            cols={[
              { id: 'name', label: t('name'), width: 'minmax(0,1fr)', sort: (s) => s.display, render: (s) => <TwoLines title={s.display} sub={s.description || s.path || s.name} /> },
              { id: 'state', label: t('status'), width: '100px', sort: (s) => Number(s.running), render: (s) => <Chip size="small" variant={s.running ? 'filled' : 'outlined'} label={t(s.running ? 'services.running' : 'services.stopped')} /> },
              {
                id: 'start', label: t('services.start_type'), width: '190px', sort: (s) => s.start,
                render: (s) => s.locked ? <Typography variant="body2" color="textSecondary">{t(`start.${s.start}`)}</Typography> : (
                  <Select fullWidth value={s.start} disabled={busy !== null} inputProps={{ 'aria-label': `${t('services.start_type')}: ${s.display}` }} sx={{ typography: 'body2' }} onChange={(e) => change(s, () => api.setServiceStart(s.name, e.target.value as StartType))}>
                    {(types.includes(s.start) ? types : [s.start, ...types]).map((x) => <MenuItem key={x} value={x}>{t(`start.${x}`)}</MenuItem>)}
                  </Select>
                ),
              },
              {
                id: 'x', label: '', width: '100px', end: true,
                render: (s) => s.locked
                  ? <Tooltip title={t('services.locked')}><Box component="span" sx={{ pr: 1.5 }}><LockIcon aria-label={t('services.locked')} sx={{ fontSize: 18, color: 'text.secondary', verticalAlign: 'middle' }} /></Box></Tooltip>
                  : <Button size="small" disabled={busy !== null || (!s.running && s.start === 'disabled')} onClick={() => toggle(s)}>{t(s.running ? 'services.stop' : 'services.start')}</Button>,
              },
            ]}
          />
        </>
      )}
    </Page>
  );
}

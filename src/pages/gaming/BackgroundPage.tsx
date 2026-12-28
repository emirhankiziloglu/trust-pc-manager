import { useEffect, useState } from 'react';
import { Alert, Box, Chip, MenuItem, Stack, TextField, Typography } from '@mui/material';
import AppsIcon from '@mui/icons-material/AppsRounded';
import { api } from '../../api';
import type { Background } from '../../api';
import { useActive, useApp } from '../../app-context';
import { AppIcon, DataTable, Empty, Failed, Loading, Panel, Section, TwoLines } from '../../ui';
import { bytes, errorText, percent } from '../../util';

type Rule = 'auto' | 'keep' | 'always' | 'pause' | 'close';
const rules: Rule[] = ['auto', 'keep', 'always', 'pause', 'close'];
const has = (list: string[], name: string) => list.some((x) => x.toLowerCase() === name.toLowerCase());

export function BackgroundPage() {
  const { t, lang, settings, save, ask } = useApp();
  const active = useActive();
  const [list, setList] = useState<Background[]>();
  const [icons, setIcons] = useState<Record<string, string>>({});
  const [error, setError] = useState('');
  useEffect(() => {
    if (!active) return;
    let on = true;
    let timer: ReturnType<typeof setTimeout>;
    const seen = new Set<string>();
    const tick = async () => {
      try {
        if (!document.hidden) {
          const p = await api.backgroundPrograms();
          if (!on) return;
          setList(p);
          setError('');
          const fresh = p.map((x) => x.path).filter((x) => !seen.has(x));
          fresh.forEach((x) => seen.add(x));
          if (fresh.length) void api.fileIcons(fresh).then((i) => on && setIcons((old) => ({ ...old, ...i })), () => {});
        }
      } catch (e) {
        if (on) setError(errorText(e, t));
      }
      if (on) timer = setTimeout(tick, 3000);
    };
    void tick();
    return () => { on = false; clearTimeout(timer); };
  }, [active, t]);

  const lists = { keep: settings.booster.keep, always: settings.booster.always, pause: settings.gaming.suspend, close: settings.gaming.close };
  const rule = (name: string): Rule => (['keep', 'always', 'pause', 'close'] as const).find((r) => has(lists[r], name)) ?? 'auto';
  const change = async (name: string, next: Rule) => {
    if (next === 'pause' && !(await ask({ title: t('bg.pause_ask', { name }), text: t('bg.pause_text'), action: t('bg.pause') }))) return;
    const of = (r: keyof typeof lists) => [...lists[r].filter((x) => x.toLowerCase() !== name.toLowerCase()), ...(next === r ? [name] : [])];
    await save({ booster: { ...settings.booster, keep: of('keep'), always: of('always') }, gaming: { ...settings.gaming, suspend: of('pause'), close: of('close') } });
  };
  const saved = (['keep', 'always', 'pause', 'close'] as const).flatMap((r) => lists[r].map((name) => ({ r, name })));
  if (error && !list) return <Failed error={error} retry={() => setError('')} />;
  if (!list) return <Loading />;
  return (
    <>
      <Typography color="textSecondary">{t('bg.about')}</Typography>
      {(settings.gaming.suspend.length > 0 || settings.gaming.close.length > 0) && <Alert severity="info">{t('bg.lists_note')}</Alert>}
      <Box sx={{ height: 'max(360px, calc(100vh - 330px))', display: 'flex', flexShrink: 0 }}>
        <DataTable
          label={t('gb.tab.background')} rows={list} id={(p) => p.path} sort={['cpu', 'desc']} height={56}
          empty={<Empty icon={<AppsIcon />} title={t('bg.none')} />}
          cols={[
            { id: 'icon', label: '', width: '32px', render: (p) => <AppIcon src={icons[p.path]} name={p.name} size={24} /> },
            {
              id: 'name', label: t('name'), width: 'minmax(0,1fr)', sort: (p) => p.name,
              render: (p) => <TwoLines title={p.name} sub={p.path} mark={p.paused ? <Chip size="small" color="warning" label={t('bg.paused')} /> : p.quiet ? <Chip size="small" color="primary" label={t('bg.quiet')} /> : undefined} />,
            },
            { id: 'cpu', label: t('live.cpu'), width: '80px', end: true, sort: (p) => p.cpu, render: (p) => percent(p.cpu, lang, 1) },
            { id: 'mem', label: t('live.ram'), width: '84px', end: true, sort: (p) => p.memory, render: (p) => bytes(p.memory, lang) },
            {
              id: 'rule', label: t('bg.rule'), width: '168px',
              render: (p) => p.protected && p.protected !== 'keep_list' && p.protected !== 'in_front' && p.protected !== 'sound'
                ? <Typography variant="body2" color="textSecondary">{t(`why_bg.${p.protected}`)}</Typography>
                : (
                  <TextField select size="small" fullWidth value={rule(p.name)} onChange={(e) => void change(p.name, e.target.value as Rule)} slotProps={{ htmlInput: { 'aria-label': `${t('bg.rule')}: ${p.name}` } }}>
                    {rules.map((r) => <MenuItem key={r} value={r}>{t(`bg.${r}`)}</MenuItem>)}
                  </TextField>
                ),
            },
          ]}
        />
      </Box>
      {saved.length > 0 && (
        <Section title={t('bg.saved')} about={t('bg.saved_about')}>
          <Panel sx={{ p: 2 }}>
            <Stack direction="row" sx={{ gap: 0.75, flexWrap: 'wrap' }}>
              {saved.map(({ r, name }) => <Chip key={r + name} label={`${name} · ${t(`bg.${r}`)}`} onDelete={() => void change(name, 'auto')} />)}
            </Stack>
          </Panel>
        </Section>
      )}
    </>
  );
}

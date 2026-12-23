import { useEffect, useState } from 'react';
import { Button, MenuItem, Stack, Switch, TextField } from '@mui/material';
import { api } from '../api';
import type { Rule, Schedule } from '../api';
import { useApp, useWork } from '../app-context';
import { RuleList } from '../rules';
import { Page, Panel, Row, Section } from '../ui';

export function SchedulePage() {
  const { t, lang, info, settings, save, toast, fail } = useApp();
  const { busy, run } = useWork();
  const [s, setS] = useState<Schedule>(settings.schedule);
  const [rules, setRules] = useState<Rule[]>([]);
  useEffect(() => { api.rules().then((all) => setRules(all.filter((r) => info.schedulable.includes(r.id))), fail); }, [fail, info.schedulable]);
  const set = (change: Partial<Schedule>) => setS({ ...s, ...change });
  // 4 January 2026 is a Sunday; the engine counts weekdays from Sunday = 0.
  const day = (i: number) => new Date(2026, 0, 4 + i).toLocaleDateString(lang, { weekday: 'long' });
  const times = [...new Set([...Array.from({ length: 48 }, (_, i) => i * 30), s.hour * 60 + s.minute])].sort((a, b) => a - b);
  const dirty = JSON.stringify(s) !== JSON.stringify(settings.schedule);
  const store = () => run('save', async () => { if (await save({ schedule: s })) toast(t('sch.saved')); });
  return (
    <Page title={t('nav.schedule')} about={t('sch.about')} scroll actions={<Button variant="contained" disabled={!dirty || !!busy || (s.enabled && !s.rules.length)} onClick={store}>{t('sch.save')}</Button>}>
      <Panel sx={{ flexShrink: 0 }}>
        <Row title={t('sch.enable')} control={<Switch checked={s.enabled} onChange={(e) => set({ enabled: e.target.checked })} slotProps={{ input: { 'aria-label': t('sch.enable') } }} />} />
      </Panel>
      {s.enabled && (
        <>
          <Section title={t('sch.when')}>
            <Stack direction="row" sx={{ gap: 1.5, pt: 0.5 }}>
              <TextField select label={t('sch.repeat')} value={s.frequency} onChange={(e) => set({ frequency: e.target.value as Schedule['frequency'] })} sx={{ width: 160 }}>
                {(['daily', 'weekly', 'monthly'] as const).map((f) => <MenuItem key={f} value={f}>{t(`sch.${f}`)}</MenuItem>)}
              </TextField>
              {s.frequency === 'weekly' && (
                <TextField select label={t('sch.day')} value={s.weekday} onChange={(e) => set({ weekday: Number(e.target.value) })} sx={{ width: 160 }}>
                  {[1, 2, 3, 4, 5, 6, 0].map((i) => <MenuItem key={i} value={i}>{day(i)}</MenuItem>)}
                </TextField>
              )}
              {s.frequency === 'monthly' && (
                <TextField select label={t('sch.day_of_month')} value={s.day} onChange={(e) => set({ day: Number(e.target.value) })} sx={{ width: 160 }}>
                  {Array.from({ length: 28 }, (_, i) => <MenuItem key={i} value={i + 1}>{i + 1}</MenuItem>)}
                </TextField>
              )}
              <TextField select label={t('sch.time')} value={s.hour * 60 + s.minute} onChange={(e) => set({ hour: Math.floor(Number(e.target.value) / 60), minute: Number(e.target.value) % 60 })} sx={{ width: 120 }}>
                {times.map((m) => <MenuItem key={m} value={m}>{`${String(Math.floor(m / 60)).padStart(2, '0')}:${String(m % 60).padStart(2, '0')}`}</MenuItem>)}
              </TextField>
            </Stack>
          </Section>
          <Section title={t('sch.what')} about={t('sch.what_about')}>
            <RuleList rules={rules} selected={new Set(s.rules)} onSelect={(x) => set({ rules: [...x] })} />
          </Section>
        </>
      )}
    </Page>
  );
}

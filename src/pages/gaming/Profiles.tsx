import { useState } from 'react';
import { Box, Button, ButtonBase, Stack, Typography } from '@mui/material';
import CheckIcon from '@mui/icons-material/CheckCircleRounded';
import { api } from '../../api';
import type { Preset, Profile } from '../../api';
import { useApp, useWork } from '../../app-context';
import { Panel, Row, Section } from '../../ui';
import { Plan, StartDialog } from './Plan';
import { ExeList, Toggle, presets, useBooster, useBoosterSettings } from './shared';

export function PresetCards({ value, onChange }: { value: Preset; onChange: (p: Preset) => void }) {
  const { t } = useApp();
  return (
    <Box role="radiogroup" aria-label={t('gb.preset_default')} sx={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(210px, 1fr))', gap: 1.5 }}>
      {presets.map((p) => {
        const on = p === value;
        return (
          <ButtonBase key={p} role="radio" aria-checked={on} onClick={() => onChange(p)} sx={{ display: 'flex', flexDirection: 'column', alignItems: 'stretch', justifyContent: 'flex-start', textAlign: 'left', p: 2, borderRadius: 4, border: 1, borderColor: on ? 'primary.main' : 'divider', bgcolor: on ? 'tonal.main' : 'background.paper', color: on ? 'tonal.text' : 'text.primary', transition: 'background-color .25s, border-color .25s', '&:hover': { borderColor: 'primary.main' } }}>
            <Stack direction="row" sx={{ alignItems: 'center', justifyContent: 'space-between', gap: 1, minHeight: 24 }}>
              <Typography variant="h6" component="span">{t(`preset.${p}`)}</Typography>
              {on && <CheckIcon sx={{ fontSize: 20 }} />}
            </Stack>
            <Typography variant="body2" sx={{ opacity: 0.85 }}>{t(`preset.${p}.about`)}</Typography>
          </ButtonBase>
        );
      })}
    </Box>
  );
}

/** Pick a profile, see exactly what it changes on this PC right now, start. */
export function BoostPage() {
  const { t, settings } = useApp();
  const b = useBooster();
  const set = useBoosterSettings();
  const [ask, setAsk] = useState(false);
  return (
    <>
      <Section title={t('gb.preset_default')} about={t('gb.preset_default_about')}>
        <PresetCards value={settings.booster.preset} onChange={(preset) => void set.booster({ preset })} />
      </Section>
      <Section title={t('gb.plan')} action={<Button variant="contained" disabled={b.now?.profile === 'gaming'} onClick={() => setAsk(true)}>{t('gb.start')}</Button>}>
        <Plan preset={settings.booster.preset} game={null} />
      </Section>
      <StartDialog open={ask} game={null} onClose={() => setAsk(false)} onStarted={() => void b.reload()} />
    </>
  );
}

export function ProfilesPage() {
  const { t, settings, toast } = useApp();
  const b = useBooster();
  const set = useBoosterSettings();
  const { busy, run } = useWork();
  const g = settings.gaming;
  const quiet = (change: Partial<typeof g.quiet>) => void set.gaming({ quiet: { ...g.quiet, ...change } });
  const choose = (p: Profile) => run(p, async () => {
    await api.setProfile(p);
    await b.reload();
    toast(p === 'balanced' ? t('game.ended') : t('game.on', { name: t(`profile.${p}`) }));
  });
  const active = b.now?.profile ?? 'balanced';
  return (
    <>
      <Section title={t('gb.own')} about={t('gb.own_about')} action={settings.booster.preset !== 'custom' && <Button size="small" variant="outlined" onClick={() => void set.booster({ preset: 'custom' })}>{t('game.activate')}</Button>}>
        <Panel>
          <Toggle title={t('game.best_power')} checked={g.best_power} set={(v) => void set.gaming({ best_power: v, ...(v && { save_power: false }) })} />
          <Toggle title={t('gb.save_power')} checked={g.save_power} set={(v) => void set.gaming({ save_power: v, ...(v && { best_power: false }) })} />
          <Toggle title={t('game.game_mode')} checked={g.game_mode} set={(v) => void set.gaming({ game_mode: v })} />
          <Toggle title={t('game.mute')} checked={g.mute_notifications} set={(v) => void set.gaming({ mute_notifications: v })} />
          <Toggle title={t('game.no_recording')} checked={g.no_recording} set={(v) => void set.gaming({ no_recording: v })} />
          <Toggle title={t('gb.max_refresh')} checked={g.max_refresh} set={(v) => void set.gaming({ max_refresh: v })} />
          <Toggle title={t('gb.background_on')} about={t('step.background.about')} checked={g.background} set={(v) => void set.gaming({ background: v })} />
        </Panel>
      </Section>
      {g.background && (
        <Section title={t('gb.quiet_how')}>
          <Panel>
            <Toggle title={t('gb.quiet.priority')} checked={g.quiet.priority} set={(v) => quiet({ priority: v })} />
            <Toggle title={t('gb.quiet.eco')} checked={g.quiet.eco} set={(v) => quiet({ eco: v })} />
            <Toggle title={t('gb.quiet.disk')} checked={g.quiet.disk} set={(v) => quiet({ disk: v })} />
            <Toggle title={t('gb.quiet.memory')} checked={g.quiet.memory} set={(v) => quiet({ memory: v })} />
            <Toggle title={t('gb.quiet.cores')} about={t(b.status?.two_kinds_of_cores ? 'gb.quiet.cores_about' : 'gb.quiet.cores_none')} disabled={!b.status?.two_kinds_of_cores} checked={g.quiet.cores && !!b.status?.two_kinds_of_cores} set={(v) => quiet({ cores: v })} />
          </Panel>
        </Section>
      )}
      <Section title={t('game.close')} about={t('game.close_about')}>
        <Panel sx={{ pt: 2 }}><ExeList label={t('game.close')} value={g.close} onChange={(close) => void set.gaming({ close })} /></Panel>
      </Section>
      <Section title={t('gb.pc_profiles')}>
        <Panel>
          {(['balanced', 'work', 'battery'] as const).map((p) => (
            <Row key={p} title={t(`profile.${p}`)} about={t(`profile.${p}.about`)} control={active === p
              ? <Typography variant="subtitle2" color="primary">{t(b.now?.automatic ? 'game.auto' : 'game.active')}</Typography>
              : <Button size="small" variant="outlined" disabled={!!busy && busy !== p} loading={busy === p} onClick={() => choose(p)}>{t('game.activate')}</Button>} />
          ))}
        </Panel>
      </Section>
    </>
  );
}

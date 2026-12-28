import { useEffect, useState } from 'react';
import { Alert, Box, Button, Chip, Dialog, DialogActions, DialogContent, DialogTitle, Typography } from '@mui/material';
import { api } from '../../api';
import type { Background, GameRef, Preset, ProfileState, Step } from '../../api';
import { useApp, useWork } from '../../app-context';
import { AppIcon, Loading, Panel, Row } from '../../ui';
import { errorText, key, percent } from '../../util';

const risk = (kind: string) => (['pause'].includes(kind) ? 'care' : ['close', 'mode', 'hdr_on', 'hdr_off', 'main_screen'].includes(kind) ? 'mild' : 'none') as 'none' | 'mild' | 'care';

/** What starting would change right now, straight from the code that would change it. */
export function Plan({ preset, game }: { preset: Preset | null; game: GameRef | null }) {
  const { t, lang, settings } = useApp();
  const [steps, setSteps] = useState<Step[]>();
  const [heavy, setHeavy] = useState<Background[]>();
  const [error, setError] = useState('');
  const id = game?.id;
  useEffect(() => {
    let on = true;
    setError('');
    api.boostPlan(preset, game).then((s) => on && setSteps(s), (e) => on && setError(errorText(e, t)));
    return () => { on = false; };
    // The game is a new object on every render; its id is what counts.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [preset, id, t, settings]);
  useEffect(() => {
    let on = true;
    api.backgroundPrograms().then((p) => on && setHeavy(p.filter((x) => !x.protected && x.cpu >= 2).slice(0, 6)), () => on && setHeavy([]));
    return () => { on = false; };
  }, []);
  if (error) return <Alert severity="error">{error}</Alert>;
  if (!steps) return <Loading />;
  const about = (s: Step) => {
    if (s.before || s.after) return `${s.before} → ${s.after}`;
    return ['background', 'close', 'pause'].includes(s.kind) ? t(key(`step.${s.kind}.about`)) : undefined;
  };
  return (
    <Box sx={{ display: 'grid', gap: 1.5 }}>
      <Panel>
        {!steps.length && <Typography variant="body2" color="textSecondary" sx={{ p: 2 }}>{t('gb.plan_none')}</Typography>}
        {steps.map((s) => {
          const r = risk(s.kind);
          return (
            <Row
              key={s.kind + s.name} title={t(key(`step.${s.kind}`), { name: s.name })} about={about(s)}
              control={<Chip size="small" variant="outlined" color={r === 'care' ? 'warning' : 'default'} label={t(`risk.${r}`)} />}
            />
          );
        })}
      </Panel>
      {steps.some((s) => s.kind === 'background') && heavy && (
        <Panel>
          <Row title={t('gb.heavy')} about={heavy.length ? undefined : t('gb.heavy_none')} />
          {heavy.map((p) => <Row key={p.path} lead={<AppIcon name={p.name} size={24} />} title={p.name} control={<Typography variant="body2">{percent(p.cpu, lang, 1)}</Typography>} />)}
        </Panel>
      )}
      <Typography variant="body2" color="textSecondary">{t('gb.plan_note')}</Typography>
    </Box>
  );
}

export function StartDialog({ open, game, onClose, onStarted }: { open: boolean; game: GameRef | null; onClose: () => void; onStarted: (s: ProfileState | null) => void }) {
  const { t, settings, toast } = useApp();
  const { busy, run } = useWork();
  const own = game && settings.booster.games[game.id]?.preset;
  const start = () => run('start', async () => {
    onStarted(await api.startBoost(game));
    toast(t('gb.started'));
    onClose();
  });
  return (
    <Dialog open={open} onClose={onClose} fullWidth maxWidth="sm">
      <DialogTitle>{t('gb.plan')}</DialogTitle>
      <DialogContent>
        <Typography color="textSecondary" sx={{ mb: 1.5 }}>{t(`preset.${own ?? settings.booster.preset}`)}{game && ` · ${game.name}`}</Typography>
        <Plan preset={null} game={game} />
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>{t('cancel')}</Button>
        <Button variant="contained" loading={busy !== null} onClick={start}>{t('gb.start_now')}</Button>
      </DialogActions>
    </Dialog>
  );
}

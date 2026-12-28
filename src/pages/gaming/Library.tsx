import { useEffect, useMemo, useState } from 'react';
import {
  Alert, Box, Button, ButtonBase, Chip, Dialog, DialogActions, DialogContent, DialogTitle, MenuItem, Stack, Switch, TextField, Typography,
} from '@mui/material';
import GameIcon from '@mui/icons-material/SportsEsportsRounded';
import { open as pick } from '@tauri-apps/plugin-dialog';
import { api } from '../../api';
import type { Game, GameSettings, Screen, SoundDevice } from '../../api';
import { useApp, useWork } from '../../app-context';
import { AppIcon, Empty, Loading, Panel, Row, Search } from '../../ui';
import { errorText, fold } from '../../util';
import { StartDialog } from './Plan';
import { gameSettings, presets, useBooster, useBoosterSettings } from './shared';

const hd = (m: { width: number; height: number }) => `${m.width} × ${m.height}`;

function GameDialog({ game, onClose, onStart }: { game: Game; onClose: () => void; onStart: () => void }) {
  const { t, settings, fail } = useApp();
  const { busy, run } = useWork();
  const set = useBoosterSettings();
  const b = useBooster();
  const [own, setOwn] = useState<GameSettings>(() => gameSettings(settings, game.id));
  const [devices, setDevices] = useState<{ screens: Screen[]; sounds: SoundDevice[] }>();
  const [error, setError] = useState('');
  useEffect(() => { api.devices().then(setDevices, (e) => setError(errorText(e, t))); }, [t]);
  const wish = (change: Partial<GameSettings['wish']>) => setOwn((o) => ({ ...o, wish: { ...o.wish, ...change } }));
  const w = own.wish;
  const screen = devices?.screens.find((s) => (w.screen ? s.id === w.screen : s.primary));
  const sizes = [...new Set(screen?.modes.map(hd))];
  const size = w.mode ? hd(w.mode) : '';
  const rates = [...new Set(screen?.modes.filter((m) => hd(m) === size).map((m) => m.hz))].sort((x, y) => y - x);
  const choose = (next: string) => {
    const best = screen?.modes.filter((m) => hd(m) === next).sort((x, y) => y.hz - x.hz)[0];
    wish({ mode: best ? { width: best.width, height: best.height, hz: best.hz } : null });
  };
  const field = { select: true, size: 'small', sx: { width: 220 } } as const;
  const named = (label: string) => ({ htmlInput: { 'aria-label': label } });
  const store = (then?: () => void) => run('save', async () => { if (await set.game(game.id, own)) { onClose(); then?.(); } });
  const remove = () => run('remove', async () => {
    const games = { ...settings.booster.games };
    delete games[game.id];
    if (await set.booster({ manual: settings.booster.manual.filter((m) => m.exe !== game.exe), games })) { await b.reload(); onClose(); }
  });
  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="sm">
      <DialogTitle>{game.name}</DialogTitle>
      <DialogContent>
        <Stack sx={{ gap: 1.5 }}>
          <Panel>
            <Row title={t('lib.boost')} control={<Switch checked={!own.off} onChange={(e) => setOwn({ ...own, off: !e.target.checked })} slotProps={{ input: { 'aria-label': t('lib.boost') } }} />} />
            {!own.off && (
              <Row title={t('lib.preset')} control={(
                <TextField {...field} value={own.preset ?? ''} onChange={(e) => setOwn({ ...own, preset: presets.find((p) => p === e.target.value) ?? null })} slotProps={{ ...named(t('lib.preset')), select: { displayEmpty: true } }}>
                  <MenuItem value="">{t('lib.as_all', { name: t(`preset.${settings.booster.preset}`) })}</MenuItem>
                  {presets.map((p) => <MenuItem key={p} value={p}>{t(`preset.${p}`)}</MenuItem>)}
                </TextField>
              )} />
            )}
          </Panel>
          {!own.off && (
            <Box>
              <Typography variant="h6" component="h3">{t('lib.display')}</Typography>
              <Typography variant="body2" color="textSecondary" sx={{ mb: 1 }}>{t('lib.display_about')}</Typography>
              {error && <Alert severity="error">{error}</Alert>}
              {!devices && !error && <Loading />}
              {devices && (
                <Panel>
                  {devices.screens.length > 1 && (
                    <Row title={t('lib.screen')} control={(
                      <TextField {...field} value={w.screen ?? ''} onChange={(e) => wish({ screen: e.target.value || null, mode: null, hdr: null, make_main: false })} slotProps={{ ...named(t('lib.screen')), select: { displayEmpty: true } }}>
                        <MenuItem value="">{t('lib.main_screen')}</MenuItem>
                        {devices.screens.map((s) => <MenuItem key={s.id} value={s.id}>{s.name} · {hd(s.mode)}</MenuItem>)}
                      </TextField>
                    )} />
                  )}
                  {screen && !screen.primary && <Row title={t('lib.make_main')} control={<Switch checked={w.make_main} onChange={(e) => wish({ make_main: e.target.checked })} slotProps={{ input: { 'aria-label': t('lib.make_main') } }} />} />}
                  <Row title={t('lib.resolution')} control={(
                    <TextField {...field} value={sizes.includes(size) ? size : ''} onChange={(e) => choose(e.target.value)} slotProps={{ ...named(t('lib.resolution')), select: { displayEmpty: true } }}>
                      <MenuItem value="">{t('lib.leave')}</MenuItem>
                      {sizes.map((s) => <MenuItem key={s} value={s}>{s}</MenuItem>)}
                    </TextField>
                  )} />
                  {w.mode && rates.length > 0 && (
                    <Row title={t('lib.rate')} control={(
                      <TextField {...field} value={rates.includes(w.mode.hz) ? w.mode.hz : ''} onChange={(e) => wish({ mode: { ...w.mode!, hz: Number(e.target.value) } })} slotProps={named(t('lib.rate'))}>
                        {rates.map((r) => <MenuItem key={r} value={r}>{r} Hz</MenuItem>)}
                      </TextField>
                    )} />
                  )}
                  <Row title={t('lib.hdr')} about={screen?.hdr === null ? t('lib.no_hdr') : undefined} control={(
                    <TextField {...field} disabled={!screen || screen.hdr === null} value={w.hdr === null ? '' : String(w.hdr)} onChange={(e) => wish({ hdr: e.target.value === '' ? null : e.target.value === 'true' })} slotProps={{ ...named(t('lib.hdr')), select: { displayEmpty: true } }}>
                      <MenuItem value="">{t('lib.leave')}</MenuItem>
                      <MenuItem value="true">{t('on')}</MenuItem>
                      <MenuItem value="false">{t('off')}</MenuItem>
                    </TextField>
                  )} />
                  <Row title={t('lib.sound')} control={(
                    <TextField {...field} value={devices.sounds.some((s) => s.id === w.sound) ? w.sound : ''} onChange={(e) => wish({ sound: e.target.value || null })} slotProps={{ ...named(t('lib.sound')), select: { displayEmpty: true } }}>
                      <MenuItem value="">{t('lib.leave')}</MenuItem>
                      {devices.sounds.map((s) => <MenuItem key={s.id} value={s.id}>{s.name}</MenuItem>)}
                    </TextField>
                  )} />
                </Panel>
              )}
            </Box>
          )}
          <Typography variant="caption" color="textSecondary" className="selectable" sx={{ overflowWrap: 'anywhere' }}>{game.exe ?? game.dir}</Typography>
          {!own.off && b.now?.profile !== 'gaming' && <Button sx={{ alignSelf: 'flex-start' }} disabled={!!busy} onClick={() => store(onStart)}>{t('lib.start')}</Button>}
        </Stack>
      </DialogContent>
      <DialogActions>
        {game.source === 'manual' && <Button color="error" disabled={!!busy} onClick={() => remove().catch(fail)} sx={{ mr: 'auto' }}>{t('lib.remove')}</Button>}
        <Button onClick={onClose}>{t('cancel')}</Button>
        <Button variant="contained" loading={busy === 'save'} onClick={() => store()}>{t('lib.save')}</Button>
      </DialogActions>
    </Dialog>
  );
}

export function Library() {
  const { t, settings, fail } = useApp();
  const b = useBooster();
  const set = useBoosterSettings();
  const [q, setQ] = useState('');
  const [chosen, setChosen] = useState<Game | null>(null);
  const [start, setStart] = useState<Game | null>(null);
  const running = b.live.at(-1)?.games ?? [];
  const shown = useMemo(() => (b.games ?? []).filter((g) => fold(g.name).includes(fold(q))).sort((x, y) => x.name.localeCompare(y.name)), [b.games, q]);
  const add = async () => {
    try {
      const exe = await pick({ title: t('lib.pick'), multiple: false, filters: [{ name: '.exe', extensions: ['exe'] }] });
      if (!exe || settings.booster.manual.some((m) => m.exe.toLowerCase() === exe.toLowerCase())) return;
      const name = exe.split('\\').at(-1)!.replace(/\.exe$/i, '');
      if (await set.booster({ manual: [...settings.booster.manual, { name, exe }] })) await b.reload();
    } catch (e) { fail(e); }
  };
  if (!b.games) return <Loading />;
  const button = <Button variant="outlined" onClick={add}>{t('lib.add')}</Button>;
  if (!b.games.length) return <Empty icon={<GameIcon />} title={t('lib.none')} text={t('lib.none_about')} action={button} />;
  return (
    <>
      <Stack direction="row" sx={{ gap: 1.5, justifyContent: 'space-between', flexWrap: 'wrap' }}><Search value={q} onChange={setQ} />{button}</Stack>
      {!shown.length && <Empty icon={<GameIcon />} title={t('no_match')} />}
      <Box sx={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(150px, 1fr))', gap: 2 }}>
        {shown.map((g) => {
          const own = settings.booster.games[g.id];
          const picture = b.pictures[g.id];
          const cover = picture?.startsWith('data:image/jpeg');
          const runs = running.some((r) => r.id === g.id);
          return (
            <ButtonBase key={g.id} onClick={() => setChosen(g)} aria-label={g.name} sx={{ display: 'flex', flexDirection: 'column', alignItems: 'stretch', justifyContent: 'flex-start', textAlign: 'left', borderRadius: 4, border: 1, borderColor: runs ? 'primary.main' : 'divider', overflow: 'hidden', bgcolor: 'background.paper', transition: 'border-color .2s, transform .2s', '&:hover': { borderColor: 'primary.main', transform: 'translateY(-2px)' } }}>
              <Box sx={{ aspectRatio: '2 / 3', display: 'grid', placeItems: 'center', bgcolor: 'background.muted', overflow: 'hidden' }}>
                {cover ? <Box component="img" src={picture} alt="" draggable={false} sx={{ width: 1, height: 1, objectFit: 'cover' }} /> : <AppIcon src={picture} name={g.name} size={56} />}
              </Box>
              <Box sx={{ p: 1.25, minWidth: 0 }}>
                <Typography variant="subtitle2" noWrap title={g.name}>{g.name}</Typography>
                <Typography variant="caption" color="textSecondary" component="p" noWrap>{t(`src.${g.source}`)}{own?.preset && !own.off ? ` · ${t(`preset.${own.preset}`)}` : ''}</Typography>
                {(runs || own?.off) && <Chip size="small" color={runs ? 'primary' : 'default'} label={t(runs ? 'lib.runs' : 'lib.off')} sx={{ mt: 0.75 }} />}
              </Box>
            </ButtonBase>
          );
        })}
      </Box>
      {chosen && <GameDialog key={chosen.id} game={chosen} onClose={() => setChosen(null)} onStart={() => setStart(chosen)} />}
      <StartDialog open={!!start} game={start && { id: start.id, name: start.name }} onClose={() => setStart(null)} onStarted={() => void b.reload()} />
    </>
  );
}

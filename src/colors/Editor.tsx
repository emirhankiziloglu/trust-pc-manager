import { useCallback, useEffect, useRef, useState } from 'react';
import type { MouseEvent } from 'react';
import { Box, Button, ButtonBase, IconButton, Menu, MenuItem, Popover, Slider, Stack, TextField, Tooltip, Typography } from '@mui/material';
import { useColorScheme } from '@mui/material/styles';
import CheckIcon from '@mui/icons-material/CheckRounded';
import CloseIcon from '@mui/icons-material/CloseRounded';
import CopyIcon from '@mui/icons-material/ContentCopyRounded';
import PickIcon from '@mui/icons-material/ColorizeRounded';
import SettingsIcon from '@mui/icons-material/SettingsRounded';
import { save as saveAs } from '@tauri-apps/plugin-dialog';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { api } from '../api';
import type { ColorScene } from '../api';
import { translate } from '../i18n';
import type { T } from '../i18n';
import { errorText } from '../util';
import { fromHsv, parseHex, shades, toHex, toHsv } from './convert';
import type { Hsv, Rgb } from './convert';

/** Sliders and boxes for a new colour. Nothing is kept until the button is pressed. */
function Adjust({ start, t, onDone }: { start: Rgb; t: T; onDone: (color: string) => void }) {
  const [hsv, setHsv] = useState<Hsv>(() => toHsv(start));
  /** The box being typed in, which may hold something unfinished. */
  const [typing, setTyping] = useState<[string, string] | null>(null);
  const rgb = fromHsv(hsv);
  const [h, s, v] = hsv;
  const css = (c: Hsv) => toHex(fromHsv(c));
  const sliders = [
    ['col.hue', h, 360, `linear-gradient(to right, ${[0, 60, 120, 180, 240, 300, 360].map((x) => css([x, 1, 1])).join()})`],
    ['col.saturation', s * 100, 100, `linear-gradient(to right, ${css([h, 0, v])}, ${css([h, 1, v])})`],
    ['col.value', v * 100, 100, `linear-gradient(to right, #000, ${css([h, s, 1])})`],
  ] as const;
  const box = (name: string, value: string, read: (text: string) => Rgb | null, max: number, width: number) => (
    <TextField
      key={name} label={name} sx={{ width }} value={typing?.[0] === name ? typing[1] : value} onBlur={() => setTyping(null)}
      onChange={(e) => { setTyping([name, e.target.value]); const next = read(e.target.value); if (next) setHsv(toHsv(next)); }}
      slotProps={{ htmlInput: { maxLength: max, spellCheck: false, sx: { px: 1 } } }}
    />
  );
  const channel = (i: number) => (text: string) => (/^\d{1,3}$/.test(text) && +text <= 255 ? (rgb.map((x, n) => (n === i ? +text : x)) as Rgb) : null);
  return (
    <Stack component="form" onSubmit={(e) => { e.preventDefault(); onDone(toHex(rgb)); }} sx={{ width: 316, p: 2, gap: 1 }}>
      <Box sx={{ height: 28, borderRadius: 2, bgcolor: toHex(rgb), border: 1, borderColor: 'divider' }} />
      {sliders.map(([name, value, max, background], i) => (
        <Slider
          key={name} aria-label={t(name)} value={value} max={max} step={max / 360} valueLabelDisplay="auto" valueLabelFormat={(x) => Math.round(x)}
          onChange={(_, x) => setHsv(hsv.map((old, n) => (n === i ? (x as number) / (i ? 100 : 1) : old)) as Hsv)}
          sx={{
            mx: 1, width: 'auto', py: 1, '& .MuiSlider-track': { display: 'none' }, '& .MuiSlider-rail': { opacity: 1, height: 12, borderRadius: 2, background },
            '& .MuiSlider-thumb': { width: 18, height: 18, bgcolor: '#fff', border: '2px solid', borderColor: 'primary.main' },
          }}
        />
      ))}
      <Stack direction="row" sx={{ gap: 1, mt: 0.5 }}>
        {['R', 'G', 'B'].map((n, i) => box(n, String(rgb[i]), channel(i), 3, 56))}
        {box('HEX', toHex(rgb), parseHex, 7, 92)}
      </Stack>
      <Button type="submit" variant="contained" size="small" sx={{ mt: 0.5 }}>{t('col.select')}</Button>
    </Stack>
  );
}

export function Editor() {
  const { setMode } = useColorScheme();
  const [scene, setScene] = useState<ColorScene | null>(null);
  const [color, setColor] = useState<string | null>(null);
  const [marked, setMarked] = useState<string[]>([]);
  const [texts, setTexts] = useState<string[]>([]);
  const [copied, setCopied] = useState<string | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const [error, setError] = useState('');
  const row = useRef<HTMLDivElement>(null);

  const t: T = useCallback((k, vars) => translate(scene?.turkish === false ? 'en' : 'tr', k, vars), [scene?.turkish]);
  const failed = (e: unknown) => setError(errorText(e, t));
  const select = (c: string | null) => { setColor(c); setMarked(c ? [c] : []); };
  const history = scene?.history ?? [];
  const put = (list: string[]) => setScene((s) => s && { ...s, history: list });

  const load = useCallback(async () => {
    const next = await api.colorScene();
    setScene(next);
    setMode(next.theme);
    setAnchor(null); setMenu(null); setError('');
    setColor(next.history[0] ?? null);
    setMarked(next.history.slice(0, 1));
    row.current?.scrollTo({ left: 0 });
  }, [setMode]);
  useEffect(() => {
    void load();
    const off = getCurrentWindow().listen('colors', () => void load());
    return () => void off.then((f) => f());
  }, [load]);

  const formats = scene?.formats;
  useEffect(() => {
    if (!color || !formats) return;
    let current = true;
    void api.colorWrite(color, formats.map((f) => f.template)).then((all) => { if (current) setTexts(all); });
    return () => { current = false; };
  }, [color, formats]);

  const add = (c: string) => { setAnchor(null); void api.colorAdd(c).then((list) => { put(list); select(c); row.current?.scrollTo({ left: 0 }); }, failed); };
  const remove = () => {
    setMenu(null);
    if (!marked.length) return;
    // The next one that stays, or else the one before.
    const at = history.indexOf(marked.at(-1)!);
    const near = history.slice(at).find((c) => !marked.includes(c)) ?? history.slice(0, at).findLast((c) => !marked.includes(c)) ?? null;
    void api.colorRemove(marked).then((list) => { put(list); select(near); }, failed);
  };
  const store = async (byFormat: boolean) => {
    setMenu(null);
    try {
      const path = await saveAs({ title: t('col.export'), defaultPath: 'colors.txt', filters: [{ name: 'TXT', extensions: ['txt'] }, { name: 'JSON', extensions: ['json'] }] });
      if (path) await api.colorExport(history.filter((c) => marked.includes(c)), byFormat, path);
    } catch (e) { failed(e); }
  };
  const copy = (name: string, text: string) => void api.shotCopyText(text).then(() => { setCopied(name); setTimeout(() => setCopied((c) => (c === name ? null : c)), 1200); }, failed);
  const click = (e: MouseEvent, c: string) => {
    if (!e.ctrlKey) return select(c);
    const next = marked.includes(c) ? marked.filter((m) => m !== c) : [...marked, c];
    if (next.length) { setMarked(next); setColor(next.at(-1)!); }
  };

  useEffect(() => {
    const press = (e: KeyboardEvent) => {
      if (anchor || menu || e.ctrlKey || e.altKey || e.metaKey) return;
      if (e.key === 'Escape' || e.key === 'Backspace') void api.colorClose();
      else if (e.key.toLowerCase() === 'i' || e.key === 'ı') void api.colorPick();
      else if (e.key === 'Delete') remove();
    };
    addEventListener('keydown', press);
    return () => removeEventListener('keydown', press);
  });

  const rgb = color ? parseHex(color)! : null;
  const [lightest, lighter, darker, darkest] = rgb ? shades(rgb).map(toHex) : [];
  const shade = (c: string | undefined, sx: object) => c && (
    <Tooltip title={c} placement="right"><ButtonBase aria-label={t('col.shade', { c })} onClick={() => add(c)} sx={{ flex: 1, bgcolor: c, ...sx }} /></Tooltip>
  );
  if (!scene) return null;
  return (
    <Stack sx={{ height: 1, bgcolor: 'background.default' }}>
      <Stack direction="row" data-tauri-drag-region sx={{ height: 48, flexShrink: 0, alignItems: 'center', pl: 2, bgcolor: 'background.frame' }}>
        <PickIcon sx={{ fontSize: 18, mr: 1, color: 'primary.main', pointerEvents: 'none' }} />
        <Typography variant="body2" sx={{ flex: 1, pointerEvents: 'none' }}>{t('nav.colors')}</Typography>
        <IconButton aria-label={t('win.close')} onClick={() => api.colorClose()} sx={{ borderRadius: 0, width: 46, height: 1, color: 'text.secondary', '&:hover': { bgcolor: '#C42B1C', color: '#fff' } }}><CloseIcon fontSize="small" /></IconButton>
      </Stack>
      <Stack direction="row" sx={{ height: 56, flexShrink: 0, alignItems: 'center', px: 2, gap: 1 }}>
        <Tooltip title={t('col.pick_key')}><Button size="small" variant="contained" startIcon={<PickIcon />} onClick={() => api.colorPick()}>{t('col.new')}</Button></Tooltip>
        <Stack
          ref={row} direction="row" role="listbox" aria-multiselectable aria-label={t('col.history')} onWheel={(e) => { row.current!.scrollLeft += e.deltaY; }}
          sx={{ flex: 1, minWidth: 0, overflowX: 'auto', '&::-webkit-scrollbar': { display: 'none' } }}
        >
          {history.map((c) => (
            <ButtonBase
              key={c} role="option" aria-selected={marked.includes(c)} aria-label={c} title={c} onClick={(e) => click(e, c)}
              onContextMenu={(e) => { e.preventDefault(); if (!marked.includes(c)) select(c); setMenu({ x: e.clientX, y: e.clientY }); }}
              sx={{ width: 32, height: 32, mx: 0.5, flexShrink: 0, borderRadius: '50%', display: 'grid', placeItems: 'center' }}
            >
              <Box sx={{ width: 28, height: 28, borderRadius: '50%', display: 'grid', placeItems: 'center', border: '2px solid', borderColor: marked.includes(c) ? c : 'transparent' }}>
                <Box sx={{ width: 20, height: 20, borderRadius: '50%', bgcolor: c, boxShadow: '0 0 0 1px var(--mui-palette-divider)' }} />
              </Box>
            </ButtonBase>
          ))}
        </Stack>
        <Tooltip title={t('nav.settings')}><IconButton size="small" aria-label={t('nav.settings')} onClick={() => api.colorSettings()}><SettingsIcon fontSize="small" /></IconButton></Tooltip>
      </Stack>
      {error && <Typography variant="body2" color="error" role="alert" sx={{ px: 2, pb: 1 }}>{error}</Typography>}
      {!color ? (
        <Stack sx={{ flex: 1, alignItems: 'center', justifyContent: 'center', gap: 1.5, color: 'text.secondary' }}>
          <PickIcon sx={{ fontSize: 40 }} /><Typography>{t('col.empty')}</Typography>
        </Stack>
      ) : (
        <Stack direction="row" sx={{ flex: 1, minHeight: 0 }}>
          <Stack sx={{ width: 40, ml: 2, height: 236, mt: 1.5, flexShrink: 0, borderRadius: 2, overflow: 'hidden', boxShadow: '0 0 0 1px var(--mui-palette-divider)' }}>
            {!anchor && shade(lightest, {})}
            {!anchor && shade(lighter, {})}
            <Tooltip title={t('col.adjust')} placement="right">
              <ButtonBase aria-label={t('col.adjust')} onClick={(e) => setAnchor(e.currentTarget)} sx={{ flex: 3, bgcolor: color }} />
            </Tooltip>
            {!anchor && shade(darker, {})}
            {!anchor && shade(darkest, {})}
          </Stack>
          <Stack sx={{ flex: 1, minWidth: 0, overflowY: 'auto', p: 1.5, gap: 1 }}>
            {scene.formats.map((f, i) => (
              <Stack key={f.name} direction="row" sx={{ minHeight: 48, flexShrink: 0, alignItems: 'center', gap: 1.5, pl: 1.5, pr: 0.5, border: 1, borderColor: 'divider', borderRadius: 2, bgcolor: 'background.paper' }}>
                <Typography variant="caption" color="textSecondary" noWrap title={f.name} sx={{ width: 52, flexShrink: 0, fontWeight: 600 }}>{f.name.toUpperCase()}</Typography>
                <Typography className="selectable" noWrap title={texts[i]} sx={{ flex: 1, minWidth: 0 }}>{texts[i]}</Typography>
                <Tooltip title={t(copied === f.name ? 'col.copied' : 'shot.copy')}>
                  <IconButton size="small" aria-label={`${t('shot.copy')} ${f.name}`} onClick={() => copy(f.name, texts[i] ?? '')}>{copied === f.name ? <CheckIcon fontSize="small" color="success" /> : <CopyIcon fontSize="small" />}</IconButton>
                </Tooltip>
              </Stack>
            ))}
          </Stack>
        </Stack>
      )}
      <Popover open={!!anchor} anchorEl={anchor} onClose={() => setAnchor(null)} anchorOrigin={{ vertical: 'center', horizontal: 48 }} transformOrigin={{ vertical: 'center', horizontal: 'left' }} slotProps={{ paper: { sx: { borderRadius: 3, border: 1, borderColor: 'divider' } } }}>
        {rgb && <Adjust start={rgb} t={t} onDone={add} />}
      </Popover>
      <Menu open={!!menu} onClose={() => setMenu(null)} anchorReference="anchorPosition" anchorPosition={menu ? { left: menu.x, top: menu.y } : undefined}>
        <MenuItem dense onClick={remove}>{t('col.remove')}</MenuItem>
        <MenuItem dense onClick={() => store(false)}>{t('col.export_color')}</MenuItem>
        <MenuItem dense onClick={() => store(true)}>{t('col.export_format')}</MenuItem>
      </Menu>
    </Stack>
  );
}

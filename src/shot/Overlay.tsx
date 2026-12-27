import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import type { PointerEvent, ReactNode } from 'react';
import { Box, ButtonBase, Divider, IconButton, Paper, Stack, Tooltip } from '@mui/material';
import type { SvgIconComponent } from '@mui/icons-material';
import ArrowIcon from '@mui/icons-material/ArrowOutwardRounded';
import BlurIcon from '@mui/icons-material/GridOnRounded';
import CloseIcon from '@mui/icons-material/CloseRounded';
import CopyIcon from '@mui/icons-material/ContentCopyRounded';
import EllipseIcon from '@mui/icons-material/RadioButtonUncheckedRounded';
import LineIcon from '@mui/icons-material/HorizontalRuleRounded';
import MarkerIcon from '@mui/icons-material/BorderColorRounded';
import NumberIcon from '@mui/icons-material/LooksOneRounded';
import PenIcon from '@mui/icons-material/GestureRounded';
import ReadIcon from '@mui/icons-material/DocumentScannerRounded';
import RectIcon from '@mui/icons-material/CropSquareRounded';
import RedoIcon from '@mui/icons-material/RedoRounded';
import SaveIcon from '@mui/icons-material/SaveAltRounded';
import TextIcon from '@mui/icons-material/TitleRounded';
import UndoIcon from '@mui/icons-material/UndoRounded';
import { emit, listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { api } from '../api';
import type { ShotAction, ShotScene } from '../api';
import { translate } from '../i18n';
import type { Key } from '../i18n';
import { barPlace, between, draw, end, font, fontSize, handles, hex, inside, lineHeight, moved, resized, straight } from './draw';
import type { Handle, Point, Rect, Shape, Tool } from './draw';

const tools: [Tool, SvgIconComponent][] = [
  ['pen', PenIcon], ['line', LineIcon], ['arrow', ArrowIcon], ['rect', RectIcon], ['ellipse', EllipseIcon],
  ['marker', MarkerIcon], ['text', TextIcon], ['number', NumberIcon], ['blur', BlurIcon],
];
const red = '#E5252A';
const colors = [red, '#FF8A00', '#FFD400', '#1FA34A', '#0B6BFF', '#8E3CF7', '#000000', '#FFFFFF'];
const middle = 4;
const sizes = [[2, 'shot.thin'], [middle, 'shot.medium'], [7, 'shot.thick']] as const;
const cursors: Record<string, string> = { '-1-1': 'nwse', '11': 'nwse', '1-1': 'nesw', '-11': 'nesw', '0-1': 'ns', '01': 'ns', '-10': 'ew', '10': 'ew' };

type Drag =
  | { kind: 'select'; from: Point; far: boolean }
  | { kind: 'move' | 'size'; from: Point; area: Rect; handle: Handle }
  | { kind: 'draw' };

/** One frozen screen: pick an area, draw on it, hand the picture over. */
export function Overlay() {
  const picture = useRef<HTMLCanvasElement>(null);
  const marks = useRef<HTMLCanvasElement>(null);
  const loupe = useRef<HTMLCanvasElement>(null);
  const bar = useRef<HTMLDivElement>(null);
  const drag = useRef<Drag | null>(null);
  const busy = useRef(false);
  const [scene, setScene] = useState<ShotScene | null>(null);
  const [page, setPage] = useState({ width: innerWidth, height: innerHeight });
  const [area, setArea] = useState<Rect | null>(null);
  const [at, setAt] = useState<Point | null>(null);
  const [dragging, setDragging] = useState(false);
  const [tool, setTool] = useState<Tool | null>(null);
  const [color, setColor] = useState(red);
  const [size, setSize] = useState<number>(middle);
  const [shapes, setShapes] = useState<Shape[]>([]);
  const [undone, setUndone] = useState<Shape[]>([]);
  const [current, setCurrent] = useState<Shape | null>(null);
  const [writing, setWriting] = useState<Shape | null>(null);
  const [place, setPlace] = useState<Point | null>(null);

  const t = (k: Key) => translate(scene?.turkish === false ? 'en' : 'tr', k);
  /** Picture pixels per page pixel. */
  const k = scene ? scene.width / page.width : 1;
  const hovered = scene && at && !area && !dragging ? scene.windows.find((w) => inside(at, w)) ?? { x: 0, y: 0, width: scene.width, height: scene.height } : null;

  const reset = () => {
    drag.current = null;
    setArea(null); setTool(null); setShapes([]); setUndone([]); setCurrent(null); setWriting(null); setDragging(false);
  };

  useEffect(() => {
    const load = async () => {
      const next = await api.shotScene();
      const pixels = await api.shotPixels();
      const c = picture.current!;
      [c.width, c.height] = [next.width, next.height];
      c.getContext('2d', { willReadFrequently: true })!.putImageData(new ImageData(new Uint8ClampedArray(pixels), next.width, next.height), 0, 0);
      busy.current = false;
      reset();
      setAt(null);
      setPage({ width: innerWidth, height: innerHeight });
      setScene(next);
      await api.shotReady();
    };
    const label = getCurrentWindow().label;
    // Closed again before the picture arrived: nothing to show.
    const start = () => void load().catch(() => {});
    const over = () => { reset(); setScene(null); picture.current!.width = marks.current!.width = 0; };
    const listeners = [
      getCurrentWindow().listen('shot', start),
      getCurrentWindow().listen('shot-over', over),
      // Only one screen has the selection.
      listen<string>('shot-active', (e) => { if (e.payload !== label) { reset(); setAt(null); } }),
    ];
    const fit = () => setPage({ width: innerWidth, height: innerHeight });
    addEventListener('resize', fit);
    start();
    return () => { removeEventListener('resize', fit); listeners.forEach((l) => void l.then((off) => off())); };
  }, []);

  useLayoutEffect(() => {
    const c = marks.current!;
    if (!scene) return;
    if (c.width !== scene.width || c.height !== scene.height) [c.width, c.height] = [scene.width, scene.height];
    const g = c.getContext('2d')!;
    g.clearRect(0, 0, c.width, c.height);
    if (!area) return;
    g.save();
    g.beginPath();
    g.rect(area.x, area.y, area.width, area.height);
    g.clip();
    draw(g, current ? [...shapes, current] : shapes, picture.current!, devicePixelRatio);
    g.restore();
  }, [scene, area, shapes, current]);

  useLayoutEffect(() => {
    if (!area || !bar.current) return setPlace(null);
    const css = { x: area.x / k, y: area.y / k, width: area.width / k, height: area.height / k };
    const next = barPlace(css, { width: bar.current.offsetWidth, height: bar.current.offsetHeight }, page);
    setPlace((old) => (old && old.x === next.x && old.y === next.y ? old : next));
  }, [area, tool, page, k, dragging]);

  const near = !area || (dragging && drag.current?.kind !== 'draw' && drag.current?.kind !== 'move');
  const pixel = (p: Point) => {
    const [r, g, b] = picture.current!.getContext('2d')!.getImageData(p.x, p.y, 1, 1).data;
    return hex(r!, g!, b!);
  };
  useLayoutEffect(() => {
    const g = loupe.current?.getContext('2d');
    if (!g || !at) return;
    g.imageSmoothingEnabled = false;
    g.fillStyle = '#000';
    g.fillRect(0, 0, 135, 135);
    g.drawImage(picture.current!, at.x - 7, at.y - 7, 15, 15, 0, 0, 135, 135);
    g.strokeStyle = '#fff';
    g.strokeRect(62.5, 62.5, 10, 10);
    g.strokeStyle = '#000';
    g.strokeRect(61.5, 61.5, 12, 12);
  });

  const add = (s: Shape) => { setShapes((old) => [...old, s]); setUndone([]); };
  const undo = () => { const last = shapes.at(-1); if (last) { setShapes(shapes.slice(0, -1)); setUndone([...undone, last]); } };
  const redo = () => { const last = undone.at(-1); if (last) { setUndone(undone.slice(0, -1)); setShapes([...shapes, last]); } };
  /** The text being written becomes a shape. Returns all shapes, because state arrives only with the next render. */
  const settle = (): Shape[] => {
    if (!writing) return shapes;
    setWriting(null);
    if (!writing.text?.trim()) return shapes;
    add(writing);
    return [...shapes, writing];
  };

  const finish = async (action: ShotAction, chosen = area) => {
    if (!scene || busy.current) return;
    busy.current = true;
    const all = settle();
    const r = chosen ?? { x: 0, y: 0, width: scene.width, height: scene.height };
    // Small print is read better when it is larger.
    const zoom = action === 'text' && Math.max(r.width, r.height) <= 2000 ? 2 : 1;
    const out = document.createElement('canvas');
    [out.width, out.height] = [r.width * zoom, r.height * zoom];
    const g = out.getContext('2d', { willReadFrequently: true })!;
    g.imageSmoothingQuality = 'high';
    g.scale(zoom, zoom);
    g.translate(-r.x, -r.y);
    g.drawImage(picture.current!, 0, 0);
    draw(g, all, picture.current!, devicePixelRatio);
    // The window closes at once; what goes wrong after that is told by a notification.
    await api.shotFinish(action, out.width, out.height, g.getImageData(0, 0, out.width, out.height).data).catch(() => api.shotClose());
  };

  const point = (e: PointerEvent): Point => {
    // The last page pixel stands for the last picture pixel, or a scaled screen could never be selected to its edge.
    const one = (v: number, length: number, max: number) => (v >= length - 1 ? max - 1 : Math.min(max - 1, Math.max(0, Math.floor(v * k))));
    return { x: one(e.clientX, page.width, scene!.width), y: one(e.clientY, page.height, scene!.height) };
  };

  const down = (e: PointerEvent<HTMLElement>) => {
    if (!scene || busy.current) return;
    if (e.button === 2) return area ? reset() : void api.shotClose();
    if (e.button !== 0) return;
    e.preventDefault(); // keeps the focus where it is
    const p = point(e);
    if (writing) return void settle();
    const handle = (e.target as HTMLElement).dataset.handle;
    if (area && !handle && tool && inside(p, area)) {
      const s: Shape = { tool, color, size, points: [p] };
      if (tool === 'number') return add(s);
      if (tool === 'text') return setWriting({ ...s, text: '' });
      drag.current = { kind: 'draw' };
      setCurrent(s);
    } else if (area && (handle || inside(p, area))) {
      drag.current = { kind: handle ? 'size' : 'move', from: p, area, handle: handle ? handles[Number(handle)]! : [0, 0] };
    } else if (!area || !shapes.length) {
      // With something drawn, a click beside the area must not throw it away.
      drag.current = { kind: 'select', from: p, far: false };
      void emit('shot-active', getCurrentWindow().label);
    } else return;
    e.currentTarget.setPointerCapture(e.pointerId);
    setDragging(true);
  };

  const move = (e: PointerEvent) => {
    if (!scene) return;
    const p = point(e);
    setAt(p);
    const d = drag.current;
    if (!d) return;
    if (d.kind === 'draw') {
      setCurrent((s) => {
        if (!s) return s;
        const free = s.tool === 'pen' || (s.tool === 'marker' && !e.shiftKey);
        const to = e.shiftKey && !free ? straight(s.points[0], p, s.tool === 'line' || s.tool === 'arrow' || s.tool === 'marker') : p;
        return { ...s, points: free ? [...s.points, to] : [s.points[0], to] };
      });
    } else if (d.kind === 'select') {
      d.far ||= Math.hypot(p.x - d.from.x, p.y - d.from.y) > 4 * k;
      if (d.far) setArea(between(d.from, e.shiftKey ? limit(straight(d.from, p, false)) : p));
    } else {
      const [dx, dy] = [p.x - d.from.x, p.y - d.from.y];
      setArea(d.kind === 'move' ? moved(d.area, dx, dy, scene) : resized(d.area, d.handle, dx, dy, scene));
    }
  };
  const limit = (p: Point): Point => ({ x: Math.min(Math.max(p.x, 0), scene!.width - 1), y: Math.min(Math.max(p.y, 0), scene!.height - 1) });

  const up = (e: PointerEvent) => {
    const d = drag.current;
    drag.current = null;
    setDragging(false);
    if (d?.kind === 'draw' && current) {
      setCurrent(null);
      const [a, b] = [current.points[0], end(current)];
      if (current.points.length > 2 || Math.hypot(a.x - b.x, a.y - b.y) > 3) add(current);
    } else if (d?.kind === 'select' && !d.far && scene) {
      // A click takes the window under the pointer.
      const p = point(e);
      const window = scene.windows.find((w) => inside(p, w)) ?? { x: 0, y: 0, width: scene.width, height: scene.height };
      if (scene.read) void finish('text', window);
      else setArea(window);
    } else if (d?.kind === 'select' && scene?.read) {
      void finish('text');
    }
  };

  useEffect(() => {
    const press = (e: KeyboardEvent) => {
      if (!scene || busy.current) return;
      const ctrl = e.ctrlKey || e.metaKey;
      const key = e.key.toLowerCase();
      if (writing) {
        // Everything else belongs to the text.
        if (key === 'escape') { e.preventDefault(); setWriting(null); }
        else if (key === 'enter' && ctrl) { e.preventDefault(); settle(); }
        return;
      }
      const step = ({ arrowleft: [-1, 0], arrowright: [1, 0], arrowup: [0, -1], arrowdown: [0, 1] } as Record<string, [number, number]>)[key];
      const onButton = document.activeElement instanceof HTMLButtonElement;
      if (key === 'escape') void api.shotClose();
      else if ((ctrl && key === 'c') || (key === 'enter' && !onButton)) void finish(scene.read ? 'text' : 'copy');
      else if (ctrl && key === 's') void finish('save');
      else if (ctrl && key === 't') void finish('text');
      else if (ctrl && key === 'a') setArea({ x: 0, y: 0, width: scene.width, height: scene.height });
      else if (ctrl && (key === 'y' || (key === 'z' && e.shiftKey))) redo();
      else if (ctrl && key === 'z') undo();
      else if (!ctrl && key === 'c' && !area && at) void api.shotCopyText(pixel(at)).finally(api.shotClose);
      else if (step && area) setArea(e.shiftKey ? resized(area, [1, 1], step[0], step[1], scene) : moved(area, step[0], step[1], scene));
      else return;
      e.preventDefault();
    };
    addEventListener('keydown', press);
    return () => removeEventListener('keydown', press);
  });

  const css = (r: Rect) => ({ left: r.x / k, top: r.y / k, width: r.width / k, height: r.height / k });
  const lit = area ?? hovered;
  const button = (title: string, Icon: SvgIconComponent, act: () => void, more: { on?: boolean; off?: boolean; main?: boolean } = {}): ReactNode => (
    <Tooltip title={title} key={title}>
      <span>
        <IconButton
          size="small" aria-label={title} aria-pressed={more.on} disabled={more.off} onClick={act}
          sx={{ borderRadius: 2, ...(more.on && { bgcolor: 'tonal.main', color: 'tonal.text' }), ...(more.main && { bgcolor: 'primary.main', color: 'primary.contrastText', '&:hover': { bgcolor: 'primary.main', filter: 'brightness(1.1)' } }) }}
        >
          <Icon sx={{ fontSize: 20 }} />
        </IconButton>
      </span>
    </Tooltip>
  );
  const line = <Divider orientation="vertical" flexItem sx={{ mx: 0.5 }} />;
  const text = writing && fontSize(writing.size);

  return (
    <Box
      onPointerDown={down} onPointerMove={move} onPointerUp={up} onPointerLeave={() => !drag.current && setAt(null)} onContextMenu={(e) => e.preventDefault()}
      onDoubleClick={(e) => area && !tool && !(e.target as HTMLElement).closest('[data-bar]') && inside({ x: e.clientX * k, y: e.clientY * k }, area) && void finish('copy')}
      sx={{ position: 'fixed', inset: 0, overflow: 'hidden', touchAction: 'none', visibility: scene ? 'visible' : 'hidden', cursor: 'crosshair', '& canvas.screen': { position: 'absolute', inset: 0, width: 1, height: 1 } }}
    >
      <canvas ref={picture} className="screen" />
      <canvas ref={marks} className="screen" />
      {lit ? (
        <Box
          sx={{ position: 'absolute', boxShadow: `0 0 0 99999px rgba(8,12,20,${area ? 0.5 : 0.35})`, outline: area ? '1px solid #fff' : '3px solid #4D94FF', outlineOffset: area ? 0 : '-3px', cursor: area ? (tool ? (tool === 'text' ? 'text' : 'crosshair') : 'move') : 'crosshair' }}
          style={css(lit)}
        >
          {area && !dragging && handles.map(([h, v], i) => (
            <Box
              key={i} data-handle={i}
              sx={{
                position: 'absolute', left: `${(h + 1) * 50}%`, top: `${(v + 1) * 50}%`, width: 18, height: 18, m: '-9px', cursor: `${cursors[`${h}${v}`]}-resize`,
                '&::after': { content: '""', position: 'absolute', inset: 5, bgcolor: '#fff', border: '1px solid #0B57C9', borderRadius: '50%', pointerEvents: 'none' },
              }}
            />
          ))}
        </Box>
      ) : <Box sx={{ position: 'absolute', inset: 0, bgcolor: 'rgba(8,12,20,.35)' }} />}

      {area && (
        <Tag style={{ left: area.x / k, top: area.y / k > 30 ? area.y / k - 28 : area.y / k + 6, marginLeft: area.y / k > 30 ? 0 : 6 }}>{area.width} × {area.height}</Tag>
      )}

      {near && at && scene && (
        <Box
          sx={{ position: 'absolute', pointerEvents: 'none', borderRadius: 3, overflow: 'hidden', bgcolor: '#10141C', color: '#fff', boxShadow: '0 4px 18px rgba(0,0,0,.45)', border: '1px solid rgba(255,255,255,.35)', width: 137 }}
          style={{ left: at.x / k + (at.x / k + 170 > page.width ? -157 : 20), top: at.y / k + (at.y / k + 215 > page.height ? -205 : 20) }}
        >
          <canvas ref={loupe} width={135} height={135} style={{ display: 'block' }} />
          <Box sx={{ px: 1, py: 0.75, typography: 'caption' }}>
            <Stack direction="row" sx={{ alignItems: 'center', gap: 0.75 }}>
              <Box sx={{ width: 12, height: 12, borderRadius: 0.75, border: '1px solid rgba(255,255,255,.5)' }} style={{ backgroundColor: pixel(at) }} />{pixel(at)}
            </Stack>
            {!area && <Box sx={{ opacity: 0.75 }}>{t('shot.color')}</Box>}
          </Box>
        </Box>
      )}

      {!area && at && !dragging && <Tag style={{ left: '50%', top: 16, transform: 'translateX(-50%)', padding: '6px 14px' }}>{t(scene?.read ? 'shot.hint_read' : 'shot.hint')}</Tag>}

      {writing && text && (
        <Box
          component="textarea" autoFocus spellCheck={false} aria-label={t('shot.text')} value={writing.text} onPointerDown={(e: PointerEvent) => e.stopPropagation()}
          onChange={(e: { target: { value: string } }) => setWriting({ ...writing, text: e.target.value })}
          sx={{ position: 'absolute', p: 0, m: 0, border: 0, outline: '1px dashed #4D94FF', outlineOffset: 3, background: 'none', resize: 'none', overflow: 'hidden', whiteSpace: 'pre', userSelect: 'text', cursor: 'text', fieldSizing: 'content', minWidth: 24 }}
          style={{ left: writing.points[0].x / k, top: writing.points[0].y / k, color: writing.color, caretColor: writing.color, font: font(text), lineHeight }}
        />
      )}

      {area && !scene?.read && !(dragging && drag.current?.kind !== 'draw') && (
        <Paper
          ref={bar} data-bar role="toolbar" aria-label={t('nav.screenshot')} onPointerDown={(e) => e.stopPropagation()}
          // A clicked button must not take the focus: Enter copies, and the text being written goes on.
          onMouseDown={(e) => e.preventDefault()}
          sx={{ position: 'absolute', p: 0.5, borderRadius: 3, border: 1, borderColor: 'divider', boxShadow: '0 6px 24px rgba(0,0,0,.35)', cursor: 'default', width: 'max-content' }}
          style={{ left: place?.x ?? 0, top: place?.y ?? 0, visibility: place ? 'visible' : 'hidden', pointerEvents: dragging ? 'none' : 'auto' }}
        >
          <Stack direction="row" sx={{ alignItems: 'center', gap: 0.25 }}>
            {tools.map(([id, Icon]) => button(t(`shot.${id}`), Icon, () => { settle(); setTool(tool === id ? null : id); }, { on: tool === id }))}
            {line}
            {button(t('shot.undo'), UndoIcon, undo, { off: !shapes.length })}
            {button(t('shot.redo'), RedoIcon, redo, { off: !undone.length })}
            {line}
            {button(t('shot.read'), ReadIcon, () => void finish('text'))}
            {button(t('shot.save'), SaveIcon, () => void finish('save'))}
            {button(t('shot.copy'), CopyIcon, () => void finish('copy'), { main: true })}
            {button(t('shot.close'), CloseIcon, () => void api.shotClose())}
          </Stack>
          {tool && tool !== 'blur' && (
            <Stack direction="row" sx={{ alignItems: 'center', gap: 0.5, pt: 0.5, mt: 0.5, borderTop: 1, borderColor: 'divider' }}>
              {colors.map((c, i) => (
                <ButtonBase
                  key={c} aria-label={`${t('shot.colors')} ${i + 1}`} aria-pressed={c === color} onClick={() => { setColor(c); setWriting((w) => w && { ...w, color: c }); }}
                  sx={{ width: 26, height: 26, borderRadius: '50%', border: 2, borderColor: c === color ? 'primary.main' : 'transparent' }}
                >
                  <Box sx={{ width: 18, height: 18, borderRadius: '50%', bgcolor: c, border: '1px solid rgba(128,128,128,.6)' }} />
                </ButtonBase>
              ))}
              {line}
              {sizes.map(([s, name]) => (
                <Tooltip title={t(name)} key={s}>
                  <ButtonBase
                    aria-label={t(name)} aria-pressed={s === size} onClick={() => { setSize(s); setWriting((w) => w && { ...w, size: s }); }}
                    sx={{ width: 28, height: 26, borderRadius: 2, bgcolor: s === size ? 'tonal.main' : undefined }}
                  >
                    <Box sx={{ width: 4 + s * 1.6, height: 4 + s * 1.6, borderRadius: '50%', bgcolor: 'text.primary' }} />
                  </ButtonBase>
                </Tooltip>
              ))}
            </Stack>
          )}
        </Paper>
      )}
    </Box>
  );
}

const Tag = ({ children, style }: { children: ReactNode; style: React.CSSProperties }) => (
  <Box sx={{ position: 'absolute', pointerEvents: 'none', px: 1, py: 0.25, borderRadius: 2, bgcolor: 'rgba(16,20,28,.88)', color: '#fff', typography: 'caption', whiteSpace: 'nowrap' }} style={style}>{children}</Box>
);

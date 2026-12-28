/** Geometry and drawing of the screenshot window. All numbers are pixels of the picture, not of the page. */

export type Point = { x: number; y: number };
export type Rect = { x: number; y: number; width: number; height: number };
export type Size = { width: number; height: number };
export type Tool = 'pen' | 'line' | 'arrow' | 'rect' | 'ellipse' | 'marker' | 'text' | 'number' | 'blur';
export type Points = [Point, ...Point[]];
export type Shape = { tool: Tool; color: string; size: number; points: Points; text?: string };
/** Which sides a handle moves: -1 left or top, 1 right or bottom, 0 neither. */
export type Handle = readonly [-1 | 0 | 1, -1 | 0 | 1];
export const handles: Handle[] = [[-1, -1], [0, -1], [1, -1], [-1, 0], [1, 0], [-1, 1], [0, 1], [1, 1]];

export const end = (s: Shape): Point => s.points.at(-1)!;
const clamp = (v: number, min: number, max: number) => Math.min(Math.max(v, min), Math.max(min, max));

/** The area between two pixels, both included. */
export const between = (a: Point, b: Point): Rect => ({
  x: Math.min(a.x, b.x), y: Math.min(a.y, b.y), width: Math.abs(a.x - b.x) + 1, height: Math.abs(a.y - b.y) + 1,
});

export const inside = (p: Point, r: Rect) => p.x >= r.x && p.y >= r.y && p.x < r.x + r.width && p.y < r.y + r.height;

export const moved = (r: Rect, dx: number, dy: number, all: Size): Rect => ({
  ...r, x: clamp(r.x + dx, 0, all.width - r.width), y: clamp(r.y + dy, 0, all.height - r.height),
});

/** Dragging a side past the opposite one turns the area over instead of making it negative. */
export function resized(r: Rect, [h, v]: Handle, dx: number, dy: number, all: Size): Rect {
  const side = (start: number, length: number, which: number, by: number, max: number): [number, number] => {
    const a = clamp(start + (which < 0 ? by : 0), 0, max);
    const b = clamp(start + length + (which > 0 ? by : 0), 0, max);
    return a === b ? [Math.min(a, max - 1), 1] : [Math.min(a, b), Math.abs(a - b)];
  };
  const [x, width] = side(r.x, r.width, h, dx, all.width);
  const [y, height] = side(r.y, r.height, v, dy, all.height);
  return { x, y, width, height };
}

/** Shift: a square, or a line in steps of 45 degrees. */
export function straight(from: Point, to: Point, line: boolean): Point {
  const [dx, dy] = [to.x - from.x, to.y - from.y];
  if (line) {
    const step = Math.PI / 4;
    const angle = Math.round(Math.atan2(dy, dx) / step) * step;
    const length = Math.hypot(dx, dy);
    return { x: Math.round(from.x + Math.cos(angle) * length), y: Math.round(from.y + Math.sin(angle) * length) };
  }
  const side = Math.max(Math.abs(dx), Math.abs(dy));
  return { x: from.x + (dx < 0 ? -side : side), y: from.y + (dy < 0 ? -side : side) };
}

/**
 * The upright bar stands right of the area and the flat one lies below it, both ending at the lower right corner.
 * Without room there they go to the left and above, and last inside the area. They never cover each other.
 */
export function barPlaces(area: Rect, side: Size, bottom: Size, page: Size, gap = 8): { side: Point; bottom: Point } {
  const [right, low] = [area.x + area.width, area.y + area.height];
  const above = area.y - gap - bottom.height;
  const flat = {
    x: clamp(right - bottom.width, gap, page.width - bottom.width - gap),
    y: low + bottom.height + 2 * gap <= page.height ? low + gap : above >= gap ? above : Math.max(gap, low - bottom.height - gap),
  };
  const fits = (p: Point) => p.x >= gap && p.y >= gap && p.x + side.width + gap <= page.width && p.y + side.height + gap <= page.height
    && (p.x + side.width <= flat.x || p.x >= flat.x + bottom.width || p.y + side.height <= flat.y || p.y >= flat.y + bottom.height);
  const y = clamp(low - side.height, gap, page.height - side.height - gap);
  const places = [right + gap, area.x - gap - side.width, right - gap - side.width]
    .flatMap((x) => [y, flat.y - gap - side.height, flat.y + bottom.height + gap].map((v) => ({ x, y: v })));
  // A very small screen: beside the flat bar, wherever there is more room.
  const last = { x: flat.x - gap - side.width >= 0 ? flat.x - gap - side.width : flat.x + bottom.width + gap, y };
  return { side: places.find(fits) ?? last, bottom: flat };
}

export const hex = (r: number, g: number, b: number) => `#${[r, g, b].map((c) => c.toString(16).padStart(2, '0')).join('').toUpperCase()}`;

export const fontSize = (size: number) => size * 4 + 8;
export const lineHeight = 1.3;
export const font = (px: number) => `600 ${px}px "Segoe UI", sans-serif`;
const isLight = (color: string) => {
  const part = (i: number) => parseInt(color.slice(i, i + 2), 16);
  return part(1) * 0.299 + part(3) * 0.587 + part(5) * 0.114 > 160;
};

/** `scale` is the screen scale, so a thin line is equally thin on every monitor. */
export function draw(c: CanvasRenderingContext2D, shapes: Shape[], picture: HTMLCanvasElement, scale: number) {
  let number = 0;
  for (const s of shapes) {
    const [from, to] = [s.points[0], end(s)];
    const width = s.size * scale;
    c.save();
    Object.assign(c, { strokeStyle: s.color, fillStyle: s.color, lineWidth: width, lineCap: 'round', lineJoin: 'round' });
    const r = between(from, to);
    switch (s.tool) {
      case 'marker':
        c.globalAlpha = 0.4;
        c.lineWidth = width * 5;
        path(c, s.points);
        break;
      case 'pen':
      case 'line':
        path(c, s.points);
        break;
      case 'arrow':
        arrow(c, from, to, width);
        break;
      case 'rect':
        c.lineJoin = 'miter';
        c.strokeRect(r.x, r.y, r.width, r.height);
        break;
      case 'ellipse':
        c.beginPath();
        c.ellipse(r.x + r.width / 2, r.y + r.height / 2, r.width / 2, r.height / 2, 0, 0, Math.PI * 2);
        c.stroke();
        break;
      case 'blur':
        mosaic(c, r, picture, scale);
        break;
      case 'number': {
        const radius = (9 + s.size * 2) * scale;
        c.beginPath();
        c.arc(from.x, from.y, radius, 0, Math.PI * 2);
        c.fill();
        c.fillStyle = isLight(s.color) ? '#000' : '#fff';
        c.font = font(radius * 1.15);
        Object.assign(c, { textAlign: 'center', textBaseline: 'middle' });
        c.fillText(String(++number), from.x, from.y + radius * 0.06);
        break;
      }
      case 'text': {
        const px = fontSize(s.size) * scale;
        c.font = font(px);
        c.textBaseline = 'middle';
        s.text?.split('\n').forEach((line, i) => c.fillText(line, from.x, from.y + (i + 0.5) * px * lineHeight));
        break;
      }
    }
    c.restore();
  }
}

function path(c: CanvasRenderingContext2D, points: Points) {
  c.beginPath();
  c.moveTo(points[0].x, points[0].y);
  // Curves through the middles of the steps: a mouse reports too few points for a smooth line.
  for (let i = 1; i < points.length - 1; i++) {
    const [p, next] = [points[i]!, points[i + 1]!];
    c.quadraticCurveTo(p.x, p.y, (p.x + next.x) / 2, (p.y + next.y) / 2);
  }
  const last = points.at(-1)!;
  c.lineTo(last.x, last.y);
  c.stroke();
}

function arrow(c: CanvasRenderingContext2D, from: Point, to: Point, width: number) {
  const length = Math.hypot(to.x - from.x, to.y - from.y);
  const head = Math.min(width * 4.5, length);
  c.translate(to.x, to.y);
  c.rotate(Math.atan2(to.y - from.y, to.x - from.x));
  c.beginPath();
  c.moveTo(-length, 0);
  c.lineTo(-head * 0.8, 0);
  c.stroke();
  c.beginPath();
  c.moveTo(0, 0);
  c.lineTo(-head, -head * 0.5);
  c.lineTo(-head * 0.8, 0);
  c.lineTo(-head, head * 0.5);
  c.fill();
}

/** Big blocks of the average colour. A soft blur of text can be undone; this leaves too little to work with. */
function mosaic(c: CanvasRenderingContext2D, r: Rect, picture: HTMLCanvasElement, scale: number) {
  const x = Math.max(0, r.x), y = Math.max(0, r.y);
  const width = Math.min(picture.width, r.x + r.width) - x, height = Math.min(picture.height, r.y + r.height) - y;
  if (width <= 0 || height <= 0) return;
  const block = 14 * scale;
  let from: HTMLCanvasElement = picture;
  let at = { x, y, width, height };
  // Halved step by step, so every pixel counts and not just the few a single big step would pick.
  while (at.width > 1 || at.height > 1) {
    const small = document.createElement('canvas');
    small.width = Math.max(1, Math.ceil(width / block), Math.ceil(at.width / 2));
    small.height = Math.max(1, Math.ceil(height / block), Math.ceil(at.height / 2));
    if (small.width >= at.width && small.height >= at.height) break;
    small.getContext('2d')!.drawImage(from, at.x, at.y, at.width, at.height, 0, 0, small.width, small.height);
    from = small;
    at = { x: 0, y: 0, width: small.width, height: small.height };
  }
  c.imageSmoothingEnabled = false;
  c.drawImage(from, at.x, at.y, at.width, at.height, x, y, width, height);
}

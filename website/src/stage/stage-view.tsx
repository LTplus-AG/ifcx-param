/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import { useEffect, useRef, useState, type ReactNode } from 'react';
import type { PartMesh, Vec3 } from '../engine/types.js';
import { AXES, drawDimensions, millimetres, type Axis } from './dimensions.js';
import { drawMark, markOf, type Mark, type MarkElements } from './marks.js';
import { posterStyle } from './poster.js';
import { DEFAULT_FILL, type Insets, type StageModel, type Viewport } from './viewport.js';

/** A solid that the drawing points out, with a note on a leader. */
export interface Callout { parts: readonly PartMesh[]; note: ReactNode }

interface StageViewProps {
  model: StageModel | undefined;
  /** Frames the product anew when it changes; the same number keeps the visitor's view. */
  opening: number;
  /** Each new number brings the first view of the product back. */
  home?: number;
  /** From the product to the camera, Z up. */
  direction?: Vec3;
  insets?: Insets;
  label: string;
  /** Dimension lines, for a product at rest on the stage. */
  dimensions?: boolean;
  fill?: number;
  callout?: Callout;
  /** A picture of the product as it opens, shown until the stage is live. */
  poster?: string;
  /** Runs once the product is on the screen, drawn live. */
  onLive?: () => void;
  children?: ReactNode;
}

const NO_INSETS: Insets = { left: 0, right: 0, top: 0, bottom: 0 };
const DEFAULT_DIRECTION: Vec3 = [0.75, -1.35, 0.6];
const HOT_MS = 1800;
const STARTS = 2;
/** The most that one event of a wheel zooms. A notch of a mouse wheel gives a hundred where a pinch gives a few. */
const NOTCH = 24;
const LINE = 16;

/** Drag, pinch and keys turn the product, and a double click brings its first view back. A plain wheel or a vertical swipe still scrolls the page. */
function listen(canvas: HTMLCanvasElement, stage: Viewport): () => void {
  const abort = new AbortController();
  const { signal } = abort;
  const pointers = new Map<number, { x: number; y: number }>();
  let pace = { x: 0, y: 0, at: 0 };
  const spread = () => {
    const [a, b] = [...pointers.values()];
    return a && b ? Math.hypot(a.x - b.x, a.y - b.y) : 0;
  };
  canvas.addEventListener('pointerdown', (event) => {
    if (event.button !== 0) return;
    pointers.set(event.pointerId, { x: event.clientX, y: event.clientY });
    pace = { x: 0, y: 0, at: event.timeStamp };
    stage.orbit.hold();
    canvas.setPointerCapture(event.pointerId);
  }, { signal });
  canvas.addEventListener('pointermove', (event) => {
    const from = pointers.get(event.pointerId);
    if (!from) return;
    const before = spread();
    pointers.set(event.pointerId, { x: event.clientX, y: event.clientY });
    if (pointers.size > 1) stage.orbit.zoom(before / (spread() || before));
    else {
      const [dx, dy, elapsed] = [event.clientX - from.x, event.clientY - from.y, Math.max(1, event.timeStamp - pace.at)];
      stage.orbit.drag(dx, dy);
      const blend = (before: number, now: number) => before * 0.6 + (now / elapsed) * 1000 * 0.4;
      pace = { x: blend(pace.x, dx), y: blend(pace.y, dy), at: event.timeStamp };
    }
    stage.wake();
  }, { signal });
  canvas.addEventListener('pointerup', (event) => {
    // A hand that stopped before it let go leaves the product where it is.
    if (pointers.delete(event.pointerId) && pointers.size === 0 && event.timeStamp - pace.at < 60) {
      stage.orbit.release(pace.x, pace.y);
      stage.wake();
    }
  }, { signal });
  canvas.addEventListener('pointercancel', (event) => { pointers.delete(event.pointerId); }, { signal });
  canvas.addEventListener('wheel', (event) => {
    if (!event.ctrlKey && !event.metaKey) return;
    event.preventDefault();
    const delta = event.deltaMode === WheelEvent.DOM_DELTA_PIXEL ? event.deltaY : event.deltaY * LINE;
    stage.orbit.zoom(Math.exp(Math.min(NOTCH, Math.max(-NOTCH, delta)) * 0.008));
    stage.wake();
  }, { signal, passive: false });
  canvas.addEventListener('dblclick', () => { stage.orbit.home(); stage.wake(); }, { signal });
  canvas.addEventListener('keydown', (event) => {
    // These belong to the browser: its own zoom, and back.
    if (event.metaKey || event.ctrlKey || event.altKey) return;
    const turns: Record<string, [number, number]> = { ArrowLeft: [-24, 0], ArrowRight: [24, 0], ArrowUp: [0, 18], ArrowDown: [0, -18] };
    const turn = turns[event.key];
    if (turn) stage.orbit.drag(...turn);
    else if (event.key === '+' || event.key === '=') stage.orbit.zoom(0.88);
    else if (event.key === '-') stage.orbit.zoom(1.14);
    else return;
    event.preventDefault();
    stage.wake();
  }, { signal });
  return () => abort.abort();
}

/** `?draw=plain` shows what a browser without WebGPU gets. */
const withoutGpu = (): string | undefined => {
  if (!navigator.gpu) return 'This browser has no WebGPU.';
  return new URLSearchParams(location.search).get('draw') === 'plain' ? 'WebGPU is switched off in the address of this page.' : undefined;
};

export function StageView({ model, opening, home = 0, direction = DEFAULT_DIRECTION, insets = NO_INSETS, label, dimensions = true, fill, callout, poster, onLive, children }: StageViewProps) {
  const host = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const groups = useRef<Record<Axis, SVGGElement | null>>({ x: null, y: null, z: null });
  const marks = useRef<Partial<MarkElements>>({});
  const mark = useRef<Mark>(undefined);
  const [stage, setStage] = useState<Viewport>();
  /** Why the product is drawn without the graphics device. */
  const [plain, setPlain] = useState(withoutGpu);
  /** A lost graphics device gets one more start. */
  const [starts, setStarts] = useState(1);
  const [near, setNear] = useState(false);
  /** The canvas has a picture of the product, so it can take over from the poster. */
  const [live, setLive] = useState(false);
  const shownOpening = useRef(-1);

  // The graphics device starts when the viewport comes close, and rests while it is out of sight.
  useEffect(() => {
    const observer = new IntersectionObserver(([entry]) => { if (entry.isIntersecting) setNear(true); }, { rootMargin: '600px 0px' });
    if (host.current) observer.observe(host.current);
    return () => observer.disconnect();
  }, []);

  useEffect(() => {
    const [element, frame] = [canvas.current, host.current];
    if (!near || !element || !frame) return undefined;
    let mounted = true;
    const gone = new AbortController();
    let stop: (() => void) | undefined;
    const begin = async (): Promise<Viewport | undefined> => {
      // A canvas that WebGPU had once gives no other context, so the drawing gets a fresh one.
      if (plain) {
        const { Drawing } = await import('./drawing.js');
        return new Drawing(element);
      }
      // Loaded only here: a browser without WebGPU never fetches the renderer.
      const [{ Stage }, light] = await Promise.all([import('./stage.js'), import('./light.js').then(({ sharedLight }) => sharedLight())]);
      return mounted ? Stage.create(element, light) : undefined;
    };
    begin().then((created) => {
      if (!created) return;
      if (!mounted) { created.destroy(); return; }
      const sized = new ResizeObserver(() => created.resize(frame.clientWidth, frame.clientHeight));
      sized.observe(frame);
      const seen = new IntersectionObserver(([entry]) => created.setVisible(entry.isIntersecting));
      seen.observe(frame);
      const unlisten = listen(element, created);
      created.onLost = () => {
        if (!mounted) return;
        if (starts < STARTS) setStarts(starts + 1);
        else setPlain('The graphics device stopped.');
      };
      created.onFrame = (info) => {
        if (shownOpening.current >= 0) setLive(true);
        drawDimensions(groups.current, info);
        const elements = marks.current;
        if (mark.current && complete(elements)) drawMark(elements, mark.current, info);
      };
      const motion = matchMedia('(prefers-reduced-motion: reduce)');
      created.setStill(motion.matches);
      motion.addEventListener('change', () => created.setStill(motion.matches), { signal: gone.signal });
      shownOpening.current = -1;
      setStage(created);
      stop = () => { sized.disconnect(); seen.disconnect(); unlisten(); created.destroy(); };
    }).catch((error: unknown) => { if (mounted && !plain) setPlain(error instanceof Error ? error.message : String(error)); });
    return () => { mounted = false; gone.abort(); stop?.(); setStage(undefined); setLive(false); };
  }, [near, plain, starts]);

  const { left, right, top, bottom } = insets;
  useEffect(() => stage?.setInsets({ left, right, top, bottom }), [stage, left, right, top, bottom]);

  const [x, y, z] = direction;
  useEffect(() => {
    if (!stage || !model) return;
    // The file is Z up and the renderer Y up.
    const view = shownOpening.current === opening ? undefined : { direction: [x, z, -y] as Vec3, now: shownOpening.current < 0, fill };
    shownOpening.current = opening;
    stage.show(model, view);
  }, [stage, model, opening, x, y, z, fill]);

  useEffect(() => {
    if (!home || !stage) return;
    stage.orbit.home();
    stage.wake();
  }, [stage, home]);

  const told = useRef(onLive);
  useEffect(() => { told.current = onLive; }, [onLive]);
  useEffect(() => { if (live) told.current?.(); }, [live]);

  const marked = callout?.parts;
  useEffect(() => {
    mark.current = marked && markOf(marked);
    stage?.wake();
  }, [stage, marked]);

  const sizes = model ? model.bounds.max.map((value, axis) => millimetres(value - model.bounds.min[axis])) : [];
  // The renderer's Y is the file's Z.
  const hot = useHot({ x: sizes[0], y: sizes[2], z: sizes[1] }, opening);

  return (
    <div ref={host} className="stage" data-live={live}>
      {poster && <img className="stage-poster" src={poster} style={posterStyle(insets, fill ?? DEFAULT_FILL)} alt="" fetchPriority="high" />}
      {/* eslint-disable-next-line jsx-a11y/prefer-tag-over-role -- a picture drawn live, which an img element cannot hold */}
      <canvas key={plain ? 'plain' : starts} ref={canvas} tabIndex={0} role="img" aria-label={`${label}. Drag or use the arrow keys to turn it.`} />
      <div className="stage-fade" />
      {dimensions && (
        <svg className="dims" aria-hidden="true">
          {AXES.map((axis) => (
            <g key={axis} ref={(element) => { groups.current[axis] = element; }} data-hot={hot.has(axis)} style={{ display: 'none' }}>
              <path /><text />
            </g>
          ))}
        </svg>
      )}
      {callout && (
        <>
          <svg className="marks" aria-hidden="true">
            <path className="far" ref={(element) => { marks.current.far = element ?? undefined; }} />
            <path className="box" ref={(element) => { marks.current.box = element ?? undefined; }} />
            <path className="near" ref={(element) => { marks.current.near = element ?? undefined; }} />
            <path className="leader" ref={(element) => { marks.current.leader = element ?? undefined; }} />
          </svg>
          <div className="mark-note" aria-hidden="true" ref={(element) => { marks.current.note = element ?? undefined; }}>{callout.note}</div>
        </>
      )}
      {plain && (
        <details className="stage-plain">
          <summary>Drawn without WebGPU</summary>
          <p>
            {plain} The shape, its sizes and its digests are the same: they come from the evaluation, which needs only WebAssembly. Your processor
            draws the picture, so it takes a moment to become sharp.
          </p>
        </details>
      )}
      {children}
    </div>
  );
}

const complete = (elements: Partial<MarkElements>): elements is MarkElements =>
  Boolean(elements.near && elements.far && elements.box && elements.leader && elements.note);

/** The axes whose size changed a moment ago. */
function useHot(sizes: Record<Axis, string | undefined>, opening: number): ReadonlySet<Axis> {
  const last = useRef({ sizes, opening });
  const [hot, setHot] = useState<ReadonlySet<Axis>>(new Set());
  const { x, y, z } = sizes;
  useEffect(() => {
    const before = last.current;
    last.current = { sizes: { x, y, z }, opening };
    if (before.opening !== opening || before.sizes.x === undefined) return undefined;
    const changed = AXES.filter((axis) => before.sizes[axis] !== { x, y, z }[axis]);
    if (!changed.length) return undefined;
    setHot(new Set(changed));
    return undefined;
  }, [x, y, z, opening]);
  useEffect(() => {
    if (!hot.size) return undefined;
    const timer = setTimeout(() => setHot(new Set()), HOT_MS);
    return () => clearTimeout(timer);
  }, [hot]);
  return hot;
}

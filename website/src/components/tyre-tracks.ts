/** Draws the two tracks of a truck in snow, seen from above, along a curve. Runs while the site is built. */

type Point = readonly [x: number, y: number];

export interface TrackOptions {
  /** A cubic Bézier curve, in the direction of travel. */
  curve: readonly [Point, Point, Point, Point];
  tyreWidth: number;
  /** From the middle of one tyre to the middle of the other. */
  gauge: number;
  /** Where fresh snow begins to cover the tracks, from 0 (start) to 1 (end). Left out: it does not snow. */
  snowFrom?: number;
}

export interface Tracks {
  /** The pressed snow under each tyre, as a line of the tyre's width. */
  beds: string[];
  /** Where each piece of tread goes. */
  treads: string[];
  /** Dots of fresh snow, by their size. */
  snow: { size: number; path: string }[];
}

const STEPS = 400;
/** The length of one piece of tread, in tyre widths. */
export const TREAD_LENGTH = 0.33;
const SNOW_SIZES = 8;
/** Where the snow has covered everything. The tracks end there. */
const SNOWED_OVER = 0.92;

const round = (value: number) => Math.round(value * 10) / 10;

/** A repeatable random number, so that every build draws the same tracks. */
function createRandom(seed: number): () => number {
  let state = seed;
  return () => {
    state = (state * 48271) % 2147483647;
    return state / 2147483647;
  };
}

function pointOnCurve([a, b, c, d]: TrackOptions['curve'], t: number): Point {
  const u = 1 - t;
  const along = (axis: 0 | 1) =>
    u ** 3 * a[axis] + 3 * u * u * t * b[axis] + 3 * u * t * t * c[axis] + t ** 3 * d[axis];
  return [along(0), along(1)];
}

/** The path of one tyre: the curve moved sideways, as points at equal distances with their direction. */
function tyrePath(curve: TrackOptions['curve'], sideways: number, distance: number) {
  const points = Array.from({ length: STEPS + 1 }, (_, step): Point => {
    const [x, y] = pointOnCurve(curve, step / STEPS);
    const [x2, y2] = pointOnCurve(curve, (step + 0.5) / STEPS);
    const angle = Math.atan2(y2 - y, x2 - x);
    return [x - Math.sin(angle) * sideways, y + Math.cos(angle) * sideways];
  });
  const stops: { x: number; y: number; angle: number }[] = [];
  let travelled = 0;
  for (let step = 1; step < points.length; step++) {
    const [x, y] = points[step - 1];
    const [x2, y2] = points[step];
    travelled += Math.hypot(x2 - x, y2 - y);
    if (travelled >= stops.length * distance) {
      stops.push({ x, y, angle: Math.atan2(y2 - y, x2 - x) });
    }
  }
  return stops;
}

export function drawTracks({ curve, tyreWidth, gauge, snowFrom }: TrackOptions): Tracks {
  const random = createRandom(11);
  const tyres = [-gauge / 2, gauge / 2];

  const paths = tyres.map((sideways) => {
    const stops = tyrePath(curve, sideways, tyreWidth * TREAD_LENGTH);
    return snowFrom === undefined ? stops : stops.slice(0, stops.length * SNOWED_OVER);
  });
  const beds = paths.map(
    (stops) => `M${stops.map(({ x, y }) => `${round(x)} ${round(y)}`).join('L')}`,
  );
  const treads = paths.flatMap((stops) =>
    stops.map(
      ({ x, y, angle }) =>
        `translate(${round(x)} ${round(y)}) rotate(${round((angle * 180) / Math.PI)})`,
    ),
  );

  const dots = Array.from({ length: SNOW_SIZES }, () => '');
  if (snowFrom !== undefined) {
    const spacing = tyreWidth / 10;
    const reach = tyreWidth * 0.72;
    for (const sideways of tyres) {
      const stops = tyrePath(curve, sideways, spacing);
      stops.forEach(({ x, y, angle }, index) => {
        const covered = (1.7 * (index / stops.length - snowFrom)) / (SNOWED_OVER - snowFrom);
        if (covered <= 0) return;
        for (let across = -reach; across <= reach; across += spacing) {
          const size = Math.floor(Math.min(1, covered * (0.6 + random() * 0.8)) * SNOW_SIZES) - 1;
          if (size < 0) continue;
          const away = across + (random() - 0.5) * spacing;
          dots[size] +=
            `M${Math.round(x - Math.sin(angle) * away)} ${Math.round(y + Math.cos(angle) * away)}h0`;
        }
      });
    }
  }

  return {
    beds,
    treads,
    snow: dots
      .map((path, index) => ({ size: round(((index + 1) / SNOW_SIZES) * tyreWidth * 0.26), path }))
      .filter(({ path }) => path),
  };
}

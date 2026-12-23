/** Little icons drawn like the crab: rows of text, one character per pixel. */
const ICONS = {
  gear: [
    "#..##..#",
    ".######.",
    ".##..##.",
    "##....##",
    "##....##",
    ".##..##.",
    ".######.",
    "#..##..#",
  ],
  back: [
    "...#....",
    "..##....",
    ".#######",
    "########",
    ".#######",
    "..##....",
    "...#....",
  ],
};

export function PixelIcon({ name, pixel = 2 }: { name: keyof typeof ICONS; pixel?: number }) {
  const rows = ICONS[name];
  const w = rows[0].length;
  return (
    <svg
      width={w * pixel} height={rows.length * pixel} viewBox={`0 0 ${w} ${rows.length}`}
      shapeRendering="crispEdges" fill="currentColor" aria-hidden
    >
      {rows.flatMap((row, y) => [...row].map((c, x) => c === "#" && <rect key={`${x},${y}`} x={x} y={y} width={1} height={1} />))}
    </svg>
  );
}

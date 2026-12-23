// Both axes use the same clock. Starting from the displayed position also
// lets the caller reverse an unfinished slide without queuing another one.
export function slide(
  from: number,
  to: number,
  move: (position: number) => void,
  done?: () => void,
) {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const start = performance.now();
  const tick = () => {
    const t = Math.min(1, (performance.now() - start) / 190);
    move(Math.round(to + (from - to) * (1 - t) ** 3));
    if (t < 1) timer = setTimeout(tick, 8);
    else done?.();
  };
  tick();
  return () => clearTimeout(timer);
}

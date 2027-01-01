import { setTimeout as delay } from "node:timers/promises";

export async function waitUntil(
  predicate: () => boolean | Promise<boolean>,
  timeoutMs: number,
  label: string | (() => string),
  intervalMs = 25,
): Promise<void> {
  const deadline = performance.now() + timeoutMs;
  // Finish each attempt before delaying and starting another.
  /* oxlint-disable no-await-in-loop */
  while (performance.now() < deadline) {
    if (await predicate()) return;
    await delay(intervalMs);
  }
  /* oxlint-enable no-await-in-loop */
  throw new Error(`Timed out waiting for: ${typeof label === "string" ? label : label()}`);
}

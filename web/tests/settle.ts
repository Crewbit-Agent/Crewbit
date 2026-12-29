import type { Page } from '@playwright/test';

// Deterministic replacement for fixed sleeps that only waited for CSS transitions/animations or a reflow to finish
// (#207 Slice 3c timing audit). It waits for two rendered frames (so a transition triggered by the previous action has
// started), then for every finite animation/transition on the document to actually finish, then two more frames.
// Infinite animations (spinners) are ignored. It throws if something is still animating after `timeout` — a real defect,
// not something to sleep through.
export async function settled(page: Page, timeout = 5000): Promise<void> {
  await page.evaluate(async (ms) => {
    const frames = () => new Promise<void>((r) => requestAnimationFrame(() => requestAnimationFrame(() => r())));
    const end = performance.now() + ms;
    await frames();
    for (;;) {
      const running = document.getAnimations().filter((a) => {
        const t = a.effect?.getComputedTiming();
        return a.playState === 'running' && t !== undefined && Number.isFinite(t.endTime);
      });
      if (!running.length) break;
      if (performance.now() > end) throw new Error(`still animating after ${ms} ms: ${running.length} animation(s)`);
      await Promise.race([Promise.allSettled(running.map((a) => a.finished)), new Promise((r) => setTimeout(r, 100))]);
    }
    await frames();
  }, timeout);
}

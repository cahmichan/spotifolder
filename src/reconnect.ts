export type WatchdogState =
  | { kind: "connected" }
  | { kind: "reconnecting"; attempt: number; retryIn: number }
  | { kind: "offline" };
export const backoff = [1000, 2000, 5000, 15000, 30000, 60000];
export const delayFor = (attempt: number) =>
  backoff[Math.min(attempt, backoff.length - 1)];

export function createWatchdog(deps: {
  connect: () => Promise<void>;
  online: () => boolean;
  schedule: (fn: () => void, ms: number) => () => void;
  onState?: (state: WatchdogState) => void;
}) {
  let attempt = 0;
  let running = false;
  let cancel: (() => void) | null = null;
  async function run() {
    cancel = null;
    if (!deps.online()) {
      deps.onState?.({ kind: "offline" });
      return;
    }
    running = true;
    try {
      await deps.connect();
      attempt = 0;
      deps.onState?.({ kind: "connected" });
    } catch {
      const retryIn = delayFor(attempt);
      attempt++;
      deps.onState?.({ kind: "reconnecting", attempt, retryIn });
      cancel = deps.schedule(() => void run(), retryIn);
    } finally {
      running = false;
    }
  }
  return {
    trigger() {
      if (running) return Promise.resolve();
      cancel?.();
      return run();
    },
    stop() {
      cancel?.();
      cancel = null;
      attempt = 0;
    },
    get pending() {
      return running || cancel !== null;
    },
  };
}

export function createErrorSkipper(limit = 3) {
  let streak = 0;
  return {
    shouldSkip() {
      if (streak >= limit) return false;
      streak++;
      return true;
    },
    reset() {
      streak = 0;
    },
  };
}

export const isDeviceLost = (error: unknown) => {
  const message =
    typeof error === "object" && error !== null && "message" in error
      ? String((error as { message: unknown }).message)
      : String(error);
  return /HTTP 404 for \/me\/player|device not found|device is not ready|Player is not ready|Connect the player first/i.test(
    message,
  );
};

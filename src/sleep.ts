export type Sleep =
  | { kind: "track"; trackId: string }
  | { kind: "time"; at: number }
  | null;
export function sleepFrom(choice: string, now: number, trackId: string | null): Sleep {
  if (choice === "track") return trackId ? { kind: "track", trackId } : null;
  const minutes = Number(choice);
  return minutes > 0 ? { kind: "time", at: now + minutes * 60000 } : null;
}
export function sleepDue(sleep: Sleep, now: number, trackId: string | null) {
  if (!sleep) return false;
  return sleep.kind === "time"
    ? now >= sleep.at
    : trackId !== null && trackId !== sleep.trackId;
}

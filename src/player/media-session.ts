export type MediaState = {
  id: string;
  name: string;
  artist: string;
  album: string;
  images: { url: string; width?: number | null; height?: number | null }[];
  paused: boolean;
  position: number;
  duration: number;
};
type Session = Pick<
  MediaSession,
  "metadata" | "playbackState" | "setActionHandler" | "setPositionState"
>;
type Actions = {
  play(): void;
  pause(): void;
  step(direction: "next" | "previous"): void;
  seek(ms: number): void;
};
export function createMediaSession(
  session: Session | undefined,
  makeMetadata: (init: MediaMetadataInit) => MediaMetadata,
  actions: Actions,
) {
  if (!session) return { update(_: MediaState | null) {} };
  const handlers: [MediaSessionAction, MediaSessionActionHandler][] = [
    ["play", () => actions.play()],
    ["pause", () => actions.pause()],
    ["nexttrack", () => actions.step("next")],
    ["previoustrack", () => actions.step("previous")],
    ["seekto", (d) => d.seekTime != null && actions.seek(d.seekTime * 1000)],
  ];
  for (const [action, fn] of handlers) {
    try {
      session.setActionHandler(action, fn);
    } catch {}
  }
  let current = "";
  return {
    update(s: MediaState | null) {
      if (!s) {
        current = "";
        session.metadata = null;
        session.playbackState = "none";
        return;
      }
      if (s.id !== current) {
        current = s.id;
        session.metadata = makeMetadata({
          title: s.name,
          artist: s.artist,
          album: s.album,
          artwork: s.images.map((i) =>
            i.width && i.height
              ? { src: i.url, sizes: `${i.width}x${i.height}`, type: "image/jpeg" }
              : { src: i.url },
          ),
        });
      }
      session.playbackState = s.paused ? "paused" : "playing";
      try {
        const duration = Math.max(0, s.duration) / 1000;
        session.setPositionState({
          duration,
          position: Math.min(duration, Math.max(0, s.position / 1000)),
          playbackRate: 1,
        });
      } catch {}
    },
  };
}

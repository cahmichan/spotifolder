import {
  queue,
  active,
  volume,
  setVolume,
  setPosition,
  paused,
  setPaused,
  setActive,
  ready,
  setReady,
  setStatus,
  rpc,
  guarded,
  mark,
  setLiked,
  showError,
  setObservedTrack,
  playbackMode,
  onError,
} from "../state";
import { createErrorSkipper, createWatchdog, isDeviceLost } from "../reconnect";
import { createMediaSession } from "./media-session";
type SdkTrack = {
  id: string;
  uri: string;
  linked_from?: { uri?: string; id?: string };
  name: string;
  artists: { name: string; uri: string }[];
  album: {
    uri: string;
    name: string;
    images: { url: string; width?: number | null; height?: number | null }[];
  };
};
type State = {
  paused: boolean;
  loading: boolean;
  position: number;
  duration: number;
  track_window: { current_track: SdkTrack };
};
type Player = {
  connect(): Promise<boolean>;
  disconnect(): void;
  activateElement(): Promise<void>;
  addListener(e: string, fn: (data: any) => void): boolean;
  pause(): Promise<void>;
  resume(): Promise<void>;
  nextTrack(): Promise<void>;
  previousTrack(): Promise<void>;
  seek(ms: number): Promise<void>;
  setVolume(v: number): Promise<void>;
  getCurrentState(): Promise<State | null>;
};
declare global {
  interface Window {
    onSpotifyWebPlaybackSDKReady: () => void;
    Spotify: { Player: new (options: object) => Player };
  }
}
let player: Player | null = null;
let device: string | null = null;
let state: State | null = null;
let at = 0;
let tickTimer: ReturnType<typeof setTimeout> | undefined;
let hiddenAt = 0;
let connecting: Promise<void> | null = null;
let loaded: Promise<void> | null = null;
let playAt: number | null = null;
let pendingStep: "next" | "previous" | null = null;
let waiters: ((id: string) => void)[] = [];
const media = createMediaSession(
  "mediaSession" in navigator ? navigator.mediaSession : undefined,
  (init) => new MediaMetadata(init),
  {
    play: () => void guarded(() => (paused() ? toggle() : Promise.resolve())),
    pause: () => void guarded(() => (paused() ? Promise.resolve() : toggle())),
    step: (direction) => void guarded(() => step(direction)),
    seek: (ms) => void guarded(() => seek(ms)),
  },
);
function syncMedia() {
  const t = state?.track_window.current_track;
  media.update(
    state && t
      ? {
          id: t.id,
          name: t.name,
          artist: t.artists.map((a) => a.name).join(", "),
          album: t.album.name,
          images: t.album.images,
          paused: state.paused,
          position: currentPosition(),
          duration: state.duration,
        }
      : null,
  );
}
function tick() {
  tickTimer = undefined;
  if (document.hidden || !state) return;
  setPosition(
    Math.min(
      state.duration,
      state.position +
        (!state.paused && !state.loading ? performance.now() - at : 0),
    ),
  );
  if (!state.paused && !state.loading) tickTimer = setTimeout(tick, 250);
}
function progress() {
  clearTimeout(tickTimer);
  tick();
}
export function currentPosition() {
  return state
    ? Math.min(
        state.duration,
        state.position +
          (!state.paused && !state.loading ? performance.now() - at : 0),
      )
    : 0;
}
function load() {
  if (loaded) return loaded;
  loaded = new Promise<void>((resolve, reject) => {
    const timer = setTimeout(() => {
      loaded = null;
      reject(
        new Error("Spotify did not load. Check your connection and try again."),
      );
    }, 15000);
    window.onSpotifyWebPlaybackSDKReady = () => {
      clearTimeout(timer);
      resolve();
    };
    const el = document.createElement("script");
    el.src = "https://sdk.scdn.co/spotify-player.js";
    el.onerror = () => {
      clearTimeout(timer);
      el.remove();
      loaded = null;
      reject(new Error("Cannot load Spotify player."));
    };
    document.head.append(el);
  });
  return loaded;
}
export function connect() {
  if (device) return Promise.resolve();
  if (connecting) return connecting;
  connecting = connectInner().finally(() => (connecting = null));
  return connecting;
}
async function connectInner() {
  setStatus("Connecting to Spotify…");
  await rpc("access_token");
  await load();
  if (!player) {
    player = new window.Spotify.Player({
      name: "Spotifolder",
      volume: volume(),
      getOAuthToken: (cb: (token: string) => void) => {
        void rpc<string>("access_token").then(cb).catch(showError);
      },
    });
    for (const kind of [
      "initialization_error",
      "authentication_error",
      "account_error",
      "playback_error",
    ])
      player.addListener(kind, ({ message }: { message: string }) => {
        showError(message);
        mark("sdk_error", 1);
        if (
          kind === "playback_error" &&
          active() &&
          playbackMode().mode === "local" &&
          skipper.shouldSkip()
        ) {
          setStatus("Skipped a track that could not play");
          void rpc("queue_action", { action: "next" }).catch(showError);
        }
      });
    player.addListener("ready", ({ device_id }: { device_id: string }) => {
      device = device_id;
      setReady(true);
      setStatus("Player ready");
      void rpc("device_ready", { id: device_id })
        .then(() => waiters.splice(0).forEach((fn) => fn(device_id)))
        .catch(showError);
      mark("sdk_ready", performance.now());
    });
    player.addListener("not_ready", () => {
      device = null;
      setReady(false);
      setActive(false);
      setStatus("Player disconnected");
      void rpc("device_ready", { id: null });
      void guarded(reconnect);
    });
    player.addListener("autoplay_failed", () =>
      setStatus("Click Play to allow audio"),
    );
    player.addListener("player_state_changed", (next: State | null) => {
      const prior = state;
      const nearEnd = !!prior && currentPosition() >= prior.duration - 5000;
      const same =
        !!next &&
        !!prior &&
        prior.track_window.current_track.id ===
          next.track_window.current_track.id;
      const rollover =
        same &&
        !next!.paused &&
        prior!.position > 1000 &&
        next!.position < 1000 &&
        nearEnd;
      const ended =
        same &&
        !!next?.paused &&
        !prior!.paused &&
        nearEnd &&
        (next.position === 0 || next.position >= next.duration - 100);
      const stepHint =
        pendingStep && next && !next.loading && next.position < 2000
          ? pendingStep
          : null;
      if (stepHint) pendingStep = null;
      state = next;
      at = performance.now();
      progress();
      setActive(!!next);
      setPaused(next?.paused ?? true);
      syncMedia();
      if (next && !next.loading) setStatus(next.paused ? "Paused" : "Playing");
      if (!next) {
        setStatus("Player ready · choose music to play");
        return;
      }
      if (
        playAt !== null &&
        !next.paused &&
        !next.loading &&
        next.position > 0
      ) {
        mark("play_latency", performance.now() - playAt);
        playAt = null;
      }
      if (!next.paused && !next.loading && next.position > 0) skipper.reset();
      const t = next.track_window.current_track;
      setObservedTrack({
        id: t.id,
        name: t.name,
        artists: t.artists.map((a) => a.name).join(", "),
        artist_id: t.artists[0]?.uri.split(":").pop() ?? "",
        album_id: t.album.uri?.split(":").pop() ?? null,
        album: t.album.name,
        image: t.album.images[0]?.url ?? null,
        duration_ms: next.duration,
        isrc: null,
      });
      void rpc("report_player_state", {
        value: {
          track: {
            id: t.id,
            name: t.name,
            artists: t.artists.map((a) => a.name).join(", "),
            artist_id: t.artists[0]?.uri.split(":").pop() ?? "",
            album_id: t.album.uri?.split(":").pop() ?? null,
            album: t.album.name,
            image: t.album.images[0]?.url ?? null,
            duration_ms: next.duration,
            isrc: null,
          },
          position: next.position,
          paused: next.paused,
          loading: next.loading,
          rollover,
          ended,
          step: stepHint,
          linked_from:
            t.linked_from?.id ?? t.linked_from?.uri?.split(":").pop() ?? null,
        },
      }).catch(showError);
      if (prior?.track_window.current_track.id !== t.id) {
        setLiked(false);
        void rpc<boolean>("liked", { id: t.id })
          .then((value) => {
            if (state?.track_window.current_track.id === t.id) setLiked(value);
          })
          .catch(showError);
      }
    });
  }
  const readyPromise = new Promise<void>((resolve, reject) => {
    const fn = () => {
      clearTimeout(timer);
      resolve();
    };
    const timer = setTimeout(() => {
      waiters = waiters.filter((w) => w !== fn);
      reject(new Error("Spotify device is not ready. Try reconnecting."));
    }, 12000);
    waiters.push(fn);
  });
  if (!(await player.connect())) setStatus("Waiting for Spotify…");
  await readyPromise;
}
export async function activate() {
  setStatus(device ? "Starting playback…" : "Connecting to Spotify…");
  await connect();
  await player!.activateElement();
  playAt = performance.now();
}
async function fade(from: number, to: number, ms = 150) {
  for (let i = 1; i <= 6; i++) {
    await new Promise((r) => setTimeout(r, ms / 6));
    await player!.setVolume(from + ((to - from) * i) / 6);
  }
}
export async function toggle() {
  await activate();
  if (!state || !state.track_window.current_track) {
    await rpc("queue_action", { action: "resume" });
  } else if (paused()) {
    try {
      await player!.setVolume(0);
      await player!.resume();
      await fade(0, volume());
    } finally {
      await player!.setVolume(volume());
    }
  } else {
    try {
      await fade(volume(), 0);
      await player!.pause();
    } finally {
      await player!.setVolume(volume());
    }
  }
}
export async function step(direction: "next" | "previous") {
  if (!active()) throw new Error("Start playback first.");
  await activate();
  if (direction === "previous" && currentPosition() > 3000) {
    await seek(0);
    return;
  }
  const native = await rpc<boolean>("step", { direction });
  if (native) {
    pendingStep = direction;
    try {
      if (direction === "next") await player!.nextTrack();
      else await player!.previousTrack();
    } catch (e) {
      pendingStep = null;
      throw e;
    }
  } else await rpc("queue_action", { action: direction });
}
export async function seek(ms: number) {
  if (!active()) throw new Error("Start playback first.");
  await player!.seek(Math.max(0, Math.min(ms, state!.duration)));
  state!.position = ms;
  at = performance.now();
  progress();
  syncMedia();
}
export async function changeVolume(v: number) {
  v = Math.max(0, Math.min(1, v));
  await player?.setVolume(v);
  setVolume(v);
  await rpc("setting", { key: "volume", value: String(v) });
}
export async function disconnect() {
  watchdog.stop();
  player?.disconnect();
  device = null;
  state = null;
  setReady(false);
  setActive(false);
  setPaused(true);
  setPosition(0);
  progress();
  syncMedia();
  await rpc("device_ready", { id: null });
}
const skipper = createErrorSkipper();
let restore = false;
const watchdog = createWatchdog({
  connect: async () => {
    player?.disconnect();
    device = null;
    setReady(false);
    await connect();
    if (restore && queue().current) {
      restore = false;
      await rpc("queue_action", { action: "resume" });
    }
  },
  online: () => navigator.onLine,
  schedule: (fn, ms) => {
    const timer = setTimeout(fn, ms);
    return () => clearTimeout(timer);
  },
  onState: (s) => {
    if (s.kind === "reconnecting")
      setStatus(`Player disconnected · retrying in ${Math.round(s.retryIn / 1000)} s`);
    else if (s.kind === "offline") setStatus("Offline · waiting for the network");
  },
});
export async function reconnect() {
  if (!player) return;
  if (!watchdog.pending)
    restore = !!state && !state.paused && playbackMode().mode === "local";
  await watchdog.trigger();
}
onError((e) => {
  if (player && isDeviceLost(e)) void reconnect();
});
setInterval(() => {
  if (!player || !device || !state || state.paused) return;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const timeout = new Promise((_, reject) => {
    timer = setTimeout(() => reject(new Error("Player heartbeat timed out")), 5000);
  });
  Promise.race([player.getCurrentState(), timeout])
    .catch(() => void guarded(reconnect))
    .finally(() => clearTimeout(timer));
}, 30000);
window.addEventListener("online", () => void guarded(reconnect));
document.addEventListener("visibilitychange", () => {
  if (document.hidden) {
    hiddenAt = Date.now();
    progress();
  } else {
    progress();
    if (hiddenAt && Date.now() - hiddenAt > 300000) void guarded(reconnect);
  }
});

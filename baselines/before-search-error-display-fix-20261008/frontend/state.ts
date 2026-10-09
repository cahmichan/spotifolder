import { createSignal } from "solid-js";
import { invoke, isTauri } from "@tauri-apps/api/core";
export type Track = {
  id: string;
  name: string;
  artists: string;
  artist_id: string;
  album_id: string | null;
  album: string | null;
  image: string | null;
  duration_ms: number;
  isrc: string | null;
};
export type Entry = { key: number; track: Track; queued?: boolean; radio_session_id?: number | null };
export type Queue = {
  source?: string;
  radio_session_id?: number | null;
  current: Entry | null;
  upcoming: Entry[];
  history: Entry[];
  shuffle: boolean;
  repeat: "off" | "all" | "one";
  dirty: boolean;
};
export const [queue, setQueue] = createSignal<Queue>({
  current: null,
  upcoming: [],
  history: [],
  shuffle: false,
  repeat: "off",
  dirty: false,
});
export const [status, setStatus] = createSignal("Starting…");
export const [error, setError] = createSignal("");
export const [queueNotice, setQueueNotice] = createSignal("");
export const [view, setView] = createSignal("library");
export const [volume, setVolume] = createSignal(0.5);
export const [position, setPosition] = createSignal(0);
export const [paused, setPaused] = createSignal(true);
export const [active, setActive] = createSignal(false);
export const [ready, setReady] = createSignal(false);
export const [signedIn, setSignedIn] = createSignal(false);
export const [offline, setOffline] = createSignal(false);
export const [liked, setLiked] = createSignal(false);
export const [selected, setSelected] = createSignal<number | null>(null);
export const [debug, setDebug] = createSignal(false);
export const [busy, setBusy] = createSignal(false);
export const rpc = <T = void>(
  command: string,
  args: Record<string, unknown> = {},
) =>
  isTauri()
    ? invoke<T>(command, args)
    : import.meta.env.DEV
      ? import("./dev-preview").then(
          (m) => m.readFixture(command, args) as Promise<T>,
        )
      : Promise.reject(new Error("Open the Windows app to use Spotify."));
export function showError(e: unknown) {
  const value =
    typeof e === "object" && e && "message" in e
      ? String(e.message)
      : String(e);
  setError(value.replace(/https?:\/\/\S+/g, "[URL]").slice(0, 300));
  if (status() === "Starting playback…" || status() === "Connecting to Spotify…")
    setStatus("Unable to start · see error above");
}
export async function guarded(fn: () => Promise<unknown>) {
  try {
    await fn();
  } catch (e) {
    showError(e);
  }
}
export function navigate(value: string) {
  setView(value);
  if (isTauri())
    void guarded(() => rpc("setting", { key: "last_view", value }));
}
export const mark = (name: string, value: number) => {
  if (isTauri()) void rpc("mark", { name, value }).catch(() => {});
};
export const formatTime = (ms: number) =>
  `${Math.floor(ms / 60000)}:${String(Math.floor(ms / 1000) % 60).padStart(2, "0")}`;

export const [observedTrack, setObservedTrack] = createSignal<Track | null>(
  null,
);
export const [playbackMode, setPlaybackMode] = createSignal<{
  mode: string;
  name?: string;
  track?: string;
}>({ mode: "local" });

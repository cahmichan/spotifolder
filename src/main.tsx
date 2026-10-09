import { render } from "solid-js/web";
import {
  createSignal,
  createMemo,
  createEffect,
  onMount,
  onCleanup,
  For,
  Show,
} from "solid-js";
import { createVirtualizer } from "@tanstack/solid-virtual";
import { listen } from "@tauri-apps/api/event";
import { isTauri } from "@tauri-apps/api/core";
import * as S from "./state";
import * as player from "./player/sdk";
import "./style.css";
import {
  LibraryBrowser,
  CollectionView,
  ArtistView,
  SearchPalette,
  ExternalQueue,
  playbackMode,
  setPlaybackMode,
  destination,
  refreshLibrary,
} from "./library";
import { RadioView, startRadio } from "./radio";
import { WindowsSettings } from "./windows-settings";
import { addToQueue } from "./queue-actions";
import { toggleFullscreen, exitFullscreen, setMiniWindow, dragWindow } from "./window-controls";
import { sleepDue, sleepFrom, type Sleep } from "./sleep";
import { Icon, type IconName } from "./icons";
type History = {
  id: number;
  name: string;
  artists: string;
  started_at: number;
  played_ms: number;
  duration_ms: number;
  end_reason: string;
};
function TrackList(props: {
  rows: S.Entry[];
  filter: string;
  action: (action: string, key?: number, delta?: number) => Promise<void>;
  playSelected: () => void;
  register: (fn: (index: number) => void) => void;
}) {
  const rows = () => props.rows;
  const filter = () => props.filter;
  const action = props.action;
  const playSelected = props.playSelected;
  let scroll!: HTMLDivElement;
  const virtual = createVirtualizer({
    get count() {
      return rows().length;
    },
    getScrollElement: () => scroll,
    estimateSize: () => 44,
    overscan: 5,
    getItemKey: (i) => rows()[i].key,
  });
  onMount(() => props.register((index) => virtual.scrollToIndex(index)));
  return (
    <div
      class="track-scroll"
      ref={scroll}
      role="listbox"
      aria-label="Upcoming tracks"
      tabIndex={0}
    >
      <div
        style={{
          height: `${virtual.getTotalSize()}px`,
          position: "relative",
        }}
      >
        <For each={virtual.getVirtualItems()}>
          {(item) => {
            const entry = () => rows()[item.index];
            return (
              <Show when={entry()}>
                <div
                  class="track-row"
                  role="option"
                  aria-selected={S.selected() === entry().key}
                  classList={{ selected: S.selected() === entry().key }}
                  style={{
                    position: "absolute",
                    top: 0,
                    left: 0,
                    width: "100%",
                    height: "44px",
                    transform: `translateY(${item.start}px)`,
                  }}
                  onClick={() => S.setSelected(entry().key)}
                  onDblClick={() => {
                    S.setSelected(entry().key);
                    playSelected();
                  }}
                >
                  <span class="index">{item.index + 1}</span>
                  <div class="track-name">
                    <strong>{entry().track.name}<Show when={entry().queued}><small class="queued-tag">Queued</small></Show></strong>
                    <span>{entry().track.artists}</span>
                  </div>
                  <span class="album-name">{entry().track.album}</span>
                  <span class="time">{S.formatTime(entry().track.duration_ms)}</span>
                  <div class="row-actions">
                    <button
                      aria-label={`Move ${entry().track.name} to top`}
                      title="Move to top"
                      onClick={() => void action("top", entry().key)}
                    >
                      <Icon name="top" size={15} />
                    </button>
                    <button
                      aria-label={`Move ${entry().track.name} up`}
                      title="Move up"
                      onClick={() => void action("move", entry().key, -1)}
                    >
                      <Icon name="up" size={15} />
                    </button>
                    <button
                      aria-label={`Move ${entry().track.name} down`}
                      title="Move down"
                      onClick={() => void action("move", entry().key, 1)}
                    >
                      <Icon name="down" size={15} />
                    </button>
                    <button
                      aria-label={`Remove ${entry().track.name}`}
                      onClick={() => void action("remove", entry().key)}
                    >
                      <Icon name="x" size={15} />
                    </button>
                  </div>
                </div>
              </Show>
            );
          }}
        </For>
      </div>
      <Show when={!rows().length}>
        <div class="empty">
          <h3>{filter() ? "No matches" : "The queue is open."}</h3>
          <p>
            {filter()
              ? "Try a different filter."
              : "Add music to choose what plays next."}
          </p>
        </div>
      </Show>
    </div>
  );
}
const shortcuts = [
  ["Space", "Play / pause"],
  ["Ctrl ← →", "Previous / next"],
  ["Shift ← →", "Seek 10 seconds"],
  ["Ctrl ↑ ↓", "Volume"],
  ["Ctrl S", "Shuffle"],
  ["Ctrl T", "Repeat"],
  ["Ctrl K", "Search"],
  ["Ctrl L", "Library"],
  ["Ctrl Q", "Queue"],
  ["Ctrl R", "Radio"],
  ["Ctrl N", "Now Playing"],
  ["Ctrl M", "Mini player"],
  ["Enter", "Play selected"],
  ["Delete", "Remove from queue"],
  ["Alt ↑ ↓", "Reorder queue"],
];
function App() {
  const [filter, setFilter] = createSignal("");
  const [input, setInput] = createSignal("");
  const [palette, setPalette] = createSignal(false);
  const [searchPalette, setSearchPalette] = createSignal(false);
  const [radioSeedSearch, setRadioSeedSearch] = createSignal(false);
  function openSearch(radioSeed = false) {
    setRadioSeedSearch(radioSeed);
    setSearchPalette(true);
  }
  const [mini, setMini] = createSignal(false);
  async function toggleMini(next = !mini()) {
    setPalette(false);
    setSearchPalette(false);
    setMini(await setMiniWindow(next));
  }
  const [scrub, setScrub] = createSignal<number | null>(null);
  const [history, setHistory] = createSignal<History[]>([]);
  const [diagnostics, setDiagnostics] = createSignal<Record<string, unknown>>(
    {},
  );
  const [largeArt, setLargeArt] = createSignal<string | null>(null);
  createEffect(() => {
    const id = current()?.album_id;
    setLargeArt(null);
    if (id && isTauri())
      void S.rpc<string | null>("album_artwork", { id })
        .then((url) => {
          if (current()?.album_id === id) setLargeArt(url);
        })
        .catch(() => {});
  });
  const titles: Record<string, string> = {
    now: "Now Playing",
    library: "Library",
    queue: "Queue",
    radio: "Radio",
    history: "History",
    settings: "Settings",
  };
  const viewTitle = () => titles[S.view()] ?? "";
  const art = () => largeArt() ?? current()?.image ?? null;
  const [renew, setRenew] = createSignal(false);
  const [renewalDays, setRenewalDays] = createSignal<number | null>(null);
  const [loginPending, setLoginPending] = createSignal(false);
  let scrollToIndex = (index: number) => {
    void index;
  };
  let search!: HTMLInputElement;
  let paste!: HTMLTextAreaElement;
  const cleanups: (() => void)[] = [];
  onCleanup(() => cleanups.forEach((fn) => fn()));
  let unlisten: (() => void) | undefined;
  onCleanup(() => unlisten?.());
  const rows = createMemo(() =>
    S.queue().upcoming.filter((e) =>
      `${e.track.name} ${e.track.artists} ${e.track.album ?? ""}`
        .toLowerCase()
        .includes(filter().toLowerCase()),
    ),
  );
  const current = () =>
    playbackMode().mode === "local"
      ? S.queue().current?.track
      : (S.observedTrack() ?? undefined);
  const [undoLabel, setUndoLabel] = createSignal("");
  let undoTimer: ReturnType<typeof setTimeout> | undefined;
  const undoable: Record<string, string> = { remove: "Removed from queue", clear: "Queue cleared", top: "Moved to top" };
  const action = (action: string, key?: number, delta?: number) =>
    S.guarded(async () => {
      await S.rpc("queue_action", { action, key, delta });
      clearTimeout(undoTimer);
      setUndoLabel(undoable[action] ?? "");
      if (undoable[action]) undoTimer = setTimeout(() => setUndoLabel(""), 8000);
    });
  const [sleep, setSleep] = createSignal<Sleep>(null);
  const [sleepChoice, setSleepChoice] = createSignal("off");
  const checkSleep = () => {
    if (!sleepDue(sleep(), Date.now(), S.observedTrack()?.id ?? null)) return;
    setSleep(null);
    setSleepChoice("off");
    if (!S.paused()) void S.guarded(player.toggle);
    S.setStatus("Sleep timer paused playback");
  };
  createEffect(checkSleep);
  const sleepTimer = setInterval(checkSleep, 1000);
  onCleanup(() => clearInterval(sleepTimer));
  async function signIn() {
    if (S.busy()) return;
    S.setBusy(true);
    setLoginPending(true);
    try {
      S.setStatus("Complete sign in in your browser…");
      await S.rpc("login");
      S.setSignedIn(true);
      setRenew(false);
      void S.guarded(() => S.rpc("library_sync"));
      await player.connect();
    } catch (e) {
      S.showError(e);
      S.setStatus(
        S.ready()
          ? "Player ready"
          : S.signedIn()
            ? "Signed in · reconnect the player"
            : "Sign in to start listening",
      );
    } finally {
      S.setBusy(false);
      setLoginPending(false);
    }
  }
  async function load(mode: string, albumId?: string) {
    S.setBusy(true);
    try {
      let ids: string[] = [];
      let album = !!albumId;
      if (albumId) ids = [albumId];
      else {
        const values = input().trim().split(/\s+/).filter(Boolean);
        for (const value of values) {
          const match =
            value.match(/^spotify:(track|album):([A-Za-z0-9]{22})$/) ||
            value.match(
              /^https:\/\/open\.spotify\.com\/(?:intl-[^/]+\/)?(track|album)\/([A-Za-z0-9]{22})(?:\?.*)?$/,
            );
          if (!match)
            throw new Error("Paste Spotify track links or one album link.");
          if (match[1] === "album") {
            if (values.length !== 1)
              throw new Error("Paste one album at a time.");
            album = true;
          }
          ids.push(match[2]);
        }
      }
      if (mode === "replace") await player.activate();
      if (mode === "enqueue" && !album) await S.rpc("play_cached_tracks", { ids, mode });
      else await S.rpc("load_tracks", { ids, album, mode });
      if (mode === "enqueue") S.setQueueNotice("Added to queue");
      setPalette(false);
      S.navigate("queue");
    } catch (e) {
      S.showError(e);
    } finally {
      S.setBusy(false);
    }
  }
  async function like() {
    const t = current();
    if (!t) return;
    const before = S.liked();
    S.setLiked(!before);
    try {
      await S.rpc("like", { id: t.id, liked: !before });
    } catch (e) {
      S.setLiked(before);
      S.showError(e);
    }
  }
  function select(delta: number) {
    const list = rows();
    if (!list.length) return;
    const i = list.findIndex((e) => e.key === S.selected());
    const n = Math.max(0, Math.min(list.length - 1, i + delta));
    S.setSelected(list[n].key);
    scrollToIndex(n);
  }
  function playSelected() {
    const key = S.selected();
    if (key !== null)
      void S.guarded(async () => {
        await player.activate();
        await S.rpc("queue_action", { action: "play", key });
      });
  }
  function keys(e: KeyboardEvent) {
    if (e.key === "F11") {
      if (!e.repeat) void S.guarded(toggleFullscreen);
      e.preventDefault();
      return;
    }
    if (e.ctrlKey && !e.shiftKey && e.key.toLowerCase() === "m") {
      if (!e.repeat) void S.guarded(toggleMini);
      e.preventDefault();
      return;
    }
    if (mini() && (e.key === "/" || (e.ctrlKey && "klqrn".includes(e.key.toLowerCase()))))
      void S.guarded(() => toggleMini(false));
    const target = e.target as HTMLElement;
    const typing = target.matches("input,textarea,[contenteditable=true]");
    if (searchPalette()) return;
    const listKey =
      !typing &&
      !palette() &&
      S.view() === "queue" &&
      playbackMode().mode === "local";
    if (
      (e.key === "Enter" || e.key === " ") &&
      target.closest("button") &&
      !e.ctrlKey &&
      !e.shiftKey
    )
      return;
    if (palette() && e.key === "Tab") {
      const controls = Array.from(
        document.querySelectorAll<HTMLElement>(
          ".modal button:not(:disabled),.modal textarea",
        ),
      );
      const first = controls[0],
        last = controls[controls.length - 1];
      if (e.shiftKey && target === first) {
        last?.focus();
        e.preventDefault();
        return;
      }
      if (!e.shiftKey && target === last) {
        first?.focus();
        e.preventDefault();
        return;
      }
    }
    let handled = true;
    if (
      ["F5", "F12"].includes(e.key) ||
      (e.ctrlKey && ["p", "f"].includes(e.key.toLowerCase())) ||
      (e.ctrlKey && e.shiftKey && e.key.toLowerCase() === "i") ||
      (e.altKey && e.key === "ArrowLeft")
    ) {
    } else if (e.key === "Escape") {
      setPalette(false);
      if (["artist", "collection"].includes(S.view())) S.navigate("library");
      setFilter("");
      target.blur();
    } else if (e.ctrlKey && e.shiftKey && e.key.toLowerCase() === "d") {
      S.setDebug(!S.debug());
    } else if (e.ctrlKey && e.key.toLowerCase() === "k") {
      openSearch();
    } else if (e.ctrlKey && e.key.toLowerCase() === "l") {
      S.navigate("library");
      queueMicrotask(() =>
        document.querySelector<HTMLElement>(".library-scroll")?.focus(),
      );
    } else if (e.ctrlKey && e.key.toLowerCase() === "q") {
      S.navigate("queue");
    } else if (e.ctrlKey && e.key.toLowerCase() === "r") {
      S.navigate("radio");
    } else if (e.ctrlKey && e.key.toLowerCase() === "n") {
      S.navigate("now");
    } else if (e.ctrlKey && !e.shiftKey && e.key.toLowerCase() === "d") {
      void like();
    } else if (!typing && e.ctrlKey && e.key === "ArrowRight") {
      void S.guarded(() => player.step("next"));
    } else if (!typing && e.ctrlKey && e.key === "ArrowLeft") {
      void S.guarded(() => player.step("previous"));
    } else if (e.ctrlKey && e.key === "ArrowUp") {
      void S.guarded(() => player.changeVolume(S.volume() + 0.05));
    } else if (e.ctrlKey && e.key === "ArrowDown") {
      void S.guarded(() => player.changeVolume(S.volume() - 0.05));
    } else if (!typing && e.ctrlKey && e.key.toLowerCase() === "z") {
      void action("undo");
    } else if (e.ctrlKey && e.key.toLowerCase() === "s") {
      void action("shuffle");
    } else if (e.ctrlKey && e.key.toLowerCase() === "t") {
      void action("repeat");
    } else if (!typing && e.code === "Space") {
      void S.guarded(player.toggle);
    } else if (
      listKey &&
      e.altKey &&
      (e.key === "ArrowUp" || e.key === "ArrowDown")
    ) {
      if (S.selected() !== null)
        void action("move", S.selected()!, e.key === "ArrowUp" ? -1 : 1);
    } else if (listKey && e.key === "ArrowDown") {
      select(1);
    } else if (listKey && e.key === "ArrowUp") {
      select(-1);
    } else if (listKey && e.key === "PageDown") {
      select(10);
    } else if (listKey && e.key === "PageUp") {
      select(-10);
    } else if (listKey && e.altKey && e.key === "Home") {
      if (S.selected() !== null) void action("top", S.selected()!);
    } else if (listKey && e.key === "Home") {
      select(-rows().length);
    } else if (listKey && e.key === "End") {
      select(rows().length);
    } else if (listKey && e.key === "Delete") {
      if (S.selected() !== null) void action("remove", S.selected()!);
    } else if (listKey && e.ctrlKey && e.key === "Enter") {
      const t=rows().find(e=>e.key===S.selected())?.track;
      if(t) void S.guarded(()=>startRadio("track", t.id));
    } else if (listKey && e.shiftKey && e.key === "Enter") {
      const entry = rows().find((e) => e.key === S.selected());
      if (entry)
        void S.guarded(() =>
          addToQueue(entry.track.id, entry.track.name),
        );
    } else if (listKey && e.key === "Enter") {
      playSelected();
    } else if (!typing && e.key === "/") {
      S.navigate("queue");
      queueMicrotask(() => search.focus());
    } else if (!typing && e.shiftKey && e.key === "ArrowRight") {
      void S.guarded(() => player.seek(player.currentPosition() + 10000));
    } else if (!typing && e.shiftKey && e.key === "ArrowLeft") {
      void S.guarded(() => player.seek(player.currentPosition() - 10000));
    } else handled = false;
    if (handled) e.preventDefault();
  }
  createEffect(() => {
    const next = S.queue().upcoming[0]?.track.image;
    if (next) new Image().src = next;
  });
  createEffect(() => {
    if (S.view() === "history" && isTauri())
      void S.guarded(async () => setHistory(await S.rpc<History[]>("history")));
  });
  createEffect(() => {
    if (S.debug() && isTauri())
      void S.guarded(async () =>
        setDiagnostics(await S.rpc<Record<string, unknown>>("diagnostics")),
      );
  });
  onMount(() => {
    document.addEventListener("keydown", keys);
    const fullscreenEscape = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !searchPalette() && !palette()) void S.guarded(exitFullscreen);
    };
    window.addEventListener("keydown", fullscreenEscape, true);
    onCleanup(() => window.removeEventListener("keydown", fullscreenEscape, true));
    onCleanup(() => document.removeEventListener("keydown", keys));
    document.addEventListener("contextmenu", (e) => e.preventDefault());
    document.addEventListener("securitypolicyviolation", () => {
      S.mark("csp_violation", 1);
      S.setError("A player resource was blocked. Reconnect and try again.");
    });
    requestAnimationFrame(() => {
      S.mark("first_paint", performance.now());
      requestAnimationFrame(() => {
        S.mark("interactive", performance.now());
        if (isTauri())
          void S.guarded(async () => {
            const data = await S.rpc<{
              queue: S.Queue;
              volume: number;
              view: string;
              auth_granted_at: number | null;
              offline: boolean;
            }>("bootstrap");
            S.setQueue(data.queue);
            S.setOffline(data.offline);
            S.setVolume(data.volume);
            S.setView(data.view);
            setRenew(
              !!data.auth_granted_at &&
                Date.now() - data.auth_granted_at > 170 * 86400000,
            );
            if (data.auth_granted_at) {
              const updateReminder = () => setRenewalDays(Math.max(0, Math.ceil((data.auth_granted_at! + 180 * 86400000 - Date.now()) / 86400000)));
              updateReminder();
              const reminderTimer = setInterval(updateReminder, 60000);
              cleanups.push(() => clearInterval(reminderTimer));
            }
            unlisten = await listen<S.Queue>("queue_changed", (e) =>
              S.setQueue(e.payload),
            );
            await listen<number>("rate_limited", (e) =>
              S.setError(
                `Spotify rate limited; retry in ${e.payload} seconds. Playback and Radio cannot start until then.`,
              ),
            );
            await refreshLibrary();
            cleanups.push(
              await listen<string>("media_action", e => {
                if (!S.ready()) { S.showError("Connect the player before using playback controls."); return; }
                if (e.payload === "toggle") void S.guarded(player.toggle);
                else if (e.payload === "next" || e.payload === "previous") void S.guarded(() => player.step(e.payload as "next" | "previous"));
              }),
              await listen(
                "library_updated",
                () => void S.guarded(refreshLibrary),
              ),
            );
            cleanups.push(
              await listen<{ mode: string; name?: string; track?: string }>(
                "playback_mode",
                (e) => setPlaybackMode(e.payload),
              ),
            );
            const focus = () => {
              if (S.signedIn()) {
                void S.guarded(() => S.rpc("library_sync"));
                void S.guarded(() => S.rpc("focus_player"));
              }
            };
            window.addEventListener("focus", focus);
            cleanups.push(() => window.removeEventListener("focus", focus));
            const auth = await S.rpc<boolean>("auth_status");
            S.setSignedIn(auth);
            S.setStatus(
              data.offline ? "Offline mode · cached library" : auth ? "Saved login · connecting…" : "Sign in to start listening",
            );
            if (auth) {
              void S.guarded(() => S.rpc("library_sync"));
              await player.connect();
            }
          });
        else {
          S.setStatus("Layout preview · sample queue");
          if (import.meta.env.DEV)
            void import("./dev-preview").then((m) => m.loadLayoutSample());
        }
      });
    });
  });
  const progress = () =>
    `${(100 * S.position()) / (current()?.duration_ms || 1)}%`;
  const miniView = () => (
    <div
      class="mini"
      title="Drag to move · double-click for the full player"
      onMouseDown={(e) => {
        if (e.button !== 0 || (e.target as HTMLElement).closest("button")) return;
        if (e.detail === 2) void S.guarded(() => toggleMini(false));
        else dragWindow();
      }}
    >
      <Show
        when={art()}
        fallback={<div class="mini-art art-placeholder"><Icon name="music" size={20} /></div>}
      >
        <img class="mini-art" src={art()!} alt="" draggable={false} />
      </Show>
      <div class="mini-meta">
        <strong>{current()?.name ?? "Nothing playing"}</strong>
        <span classList={{ error: !!S.error() }}>
          {S.error() || current()?.artists || S.status()}
        </span>
      </div>
      <div class="mini-controls">
        <button
          class="icon-button"
          aria-label="Previous track"
          disabled={!S.active()}
          onClick={() => void S.guarded(() => player.step("previous"))}
        >
          <Icon name="prev" size={16} />
        </button>
        <button
          class="play-button"
          aria-label={S.paused() ? "Play" : "Pause"}
          disabled={!current() || !S.ready()}
          onClick={() => void S.guarded(player.toggle)}
        >
          <Icon name={S.paused() ? "play" : "pause"} size={14} />
        </button>
        <button
          class="icon-button"
          aria-label="Next track"
          disabled={!S.active()}
          onClick={() => void S.guarded(() => player.step("next"))}
        >
          <Icon name="next" size={16} />
        </button>
      </div>
      <button
        class="icon-button mini-expand"
        aria-label="Full player"
        title="Full player · Ctrl M"
        onClick={() => void S.guarded(() => toggleMini(false))}
      >
        <Icon name="expand" size={13} />
      </button>
      <div class="mini-progress" style={{ "--fill": progress() }} />
    </div>
  );
  return (
    <Show when={!mini()} fallback={miniView()}>
    <div class="app">
      <aside>
        <div class="brand">spotifolder</div>
        <button class="search-trigger" onClick={() => openSearch()}>
          <Icon name="search" size={16} />
          Search
          <kbd>Ctrl K</kbd>
        </button>
        <nav>
          <For
            each={
              [
                ["now", "disc", "Now Playing"],
                ["library", "library", "Library"],
                ["queue", "queue", "Queue"],
                ["radio", "radio", "Radio"],
                ["history", "history", "History"],
              ] as [string, IconName, string][]
            }
          >
            {([id, icon, label]) => (
              <button
                classList={{ chosen: S.view() === id }}
                aria-current={S.view() === id ? "page" : undefined}
                onClick={() => S.navigate(id)}
              >
                <Icon name={icon} />
                {label}
                <Show when={id === "queue" && S.queue().upcoming.length}>
                  <small>{S.queue().upcoming.length}</small>
                </Show>
              </button>
            )}
          </For>
        </nav>
        <div class="rail-bottom">
          <button
            classList={{ chosen: S.view() === "settings" }}
            onClick={() => S.navigate("settings")}
          >
            <Icon name="settings" />
            Settings
          </button>
          <div class="connection" title={S.status()}>
            <i classList={{ online: S.ready() }} />
            <span>{S.status()}</span>
          </div>
        </div>
      </aside>
      <main>
        <Show when={loginPending()}>
          <div class="notice">
            Waiting for sign in in your browser…
            <button onClick={() => void S.guarded(() => S.rpc("cancel_login"))}>
              Cancel sign in
            </button>
          </div>
        </Show>
        <header classList={{ hidden: ["now", "collection", "artist"].includes(S.view()) }}>
          <h1>{viewTitle()}</h1>
          <button
            class="ghost paste-button"
            onClick={() => {
              setPalette(true);
              queueMicrotask(() => paste.focus());
            }}
          >
            <Icon name="link" size={15} />
            Add links
          </button>
        </header>
        <Show when={undoLabel()}><div class="notice queue-notice" role="status">{undoLabel()}<button onClick={()=>void action("undo")}>Undo</button><button class="icon-button" aria-label="Dismiss undo notification" onClick={()=>setUndoLabel("")}><Icon name="x" size={14} /></button></div></Show>
        <Show when={S.queueNotice()}><div class="notice queue-notice" role="status">{S.queueNotice()}<button onClick={()=>{S.setQueueNotice("");S.navigate("queue");setPalette(false);setSearchPalette(false);}}>View queue</button><button class="icon-button" aria-label="Dismiss queue notification" onClick={()=>S.setQueueNotice("")}><Icon name="x" size={14} /></button></div></Show>
        <Show when={S.error()}>
          <div class="notice error" role="alert">
            {S.error()}
            <button class="icon-button" aria-label="Dismiss error" onClick={() => S.setError("")}>
              <Icon name="x" size={14} />
            </button>
          </div>
        </Show>
        <Show when={renew()}>
          <div class="notice">
            Your Spotify connection needs renewing soon.
            <button onClick={signIn}>Sign in again</button>
          </div>
        </Show>
        <Show when={!S.signedIn()}>
          <div class="notice">
            {S.offline() ? "Offline mode: browse cached music. Restart normally to connect to Spotify." : "Connect your Spotify Premium account to listen here."}
            <button disabled={S.offline() || S.busy()} onClick={signIn}>
              Sign in with Spotify
            </button>
          </div>
        </Show>
        <Show when={playbackMode().mode === "remote"}>
          <div class="notice">
            Playing on {playbackMode().name}: {playbackMode().track}
            <button
              onClick={() =>
                void S.guarded(async () => {
                  await player.activate();
                  await S.rpc("transfer_here");
                })
              }
            >
              Transfer here
            </button>
          </div>
        </Show>
        <Show when={S.view() === "library"}>
          <LibraryBrowser />
        </Show>
        <Show when={S.view() === "collection"}>
          <Show when={destination()} keyed>
            {(_) => <CollectionView />}
          </Show>
        </Show>
        <Show when={S.view() === "artist"}>
          <Show when={destination()} keyed>
            {(_) => <ArtistView />}
          </Show>
        </Show>
        <Show when={searchPalette()}>
          <SearchPalette radioSeed={radioSeedSearch()} close={() => setSearchPalette(false)} />
        </Show>
        <Show when={S.view() === "queue" && playbackMode().mode !== "local"}>
          <ExternalQueue />
        </Show>
        <Show when={S.view() === "now"}>
          <section class="now-view">
            <Show
              when={current()}
              fallback={
                <div class="empty">
                  <Icon name="disc" size={28} />
                  <h3>Nothing playing</h3>
                  <p>Pick something from your library or search with Ctrl K.</p>
                </div>
              }
            >
              <div
                class="ambient"
                style={{ "background-image": art() ? `url("${art()}")` : "none" }}
              />
              <Show
                when={art()}
                fallback={
                  <div class="now-art art-placeholder">
                    <Icon name="music" size={64} />
                  </div>
                }
              >
                <img class="now-art" src={art()!} alt="Album artwork" />
              </Show>
              <div class="now-meta">
                <span class="eyebrow">
                  {S.active() && !S.paused() ? "Now playing" : "Up next"}
                </span>
                <h2>{current()?.name}</h2>
                <p>
                  {current()?.artists}
                  <Show when={current()?.album}> · {current()?.album}</Show>
                </p>
              </div>
              <div class="now-actions">
                <button
                  class="primary"
                  disabled={!S.ready()}
                  onClick={() => void S.guarded(player.toggle)}
                >
                  <Icon name={S.paused() ? "play" : "pause"} size={15} />
                  {S.paused() ? "Play" : "Pause"}
                </button>
                <button class="ghost" onClick={() => S.navigate("queue")}>
                  View queue
                </button>
              </div>
            </Show>
          </section>
        </Show>
        <Show when={S.view() === "queue" && playbackMode().mode === "local"}>
          <section class="queue-panel">
            <div class="section-title">
              <div>
                <h2>
                  Up next <span>{S.queue().upcoming.length}</span>
                </h2>
                <p>
                  {S.queue().dirty
                    ? "Changes will apply at the next song."
                    : "Your listening order."}
                </p>
              </div>
              <div class="tools">
                <input
                  ref={search}
                  aria-label="Filter queue"
                  placeholder="Filter queue /"
                  value={filter()}
                  onInput={(e) => setFilter(e.currentTarget.value)}
                />
                <button
                  class="ghost"
                  disabled={!S.queue().upcoming.length}
                  onClick={() => void action("clear")}
                >
                  Clear
                </button>
              </div>
            </div>
            <Show when={current()}>
              <div class="current-row">
                <Show
                  when={current()?.image}
                  fallback={<div class="art-placeholder"><Icon name="music" size={16} /></div>}
                >
                  <img src={current()!.image!} alt="" />
                </Show>
                <div>
                  <strong>{current()?.name}</strong>
                  <span>{current()?.artists}</span>
                </div>
                <small classList={{ live: S.active() && !S.paused() }}>
                  <Show when={S.active() && !S.paused()} fallback="Current">
                    <span class="bars" aria-hidden="true"><i /><i /><i /></span>
                    Playing
                  </Show>
                </small>
              </div>
            </Show>
            <div class="columns">
              <span>#</span>
              <span>Title</span>
              <span>Album</span>
              <span class="time">Time</span>
              <span />
            </div>
            <TrackList
              rows={rows()}
              filter={filter()}
              action={action}
              playSelected={playSelected}
              register={(fn) => (scrollToIndex = fn)}
            />
            <footer class="queue-hint">
              Enter to play · Delete to remove · Alt ↑ / ↓ to reorder
            </footer>
          </section>
        </Show>
        <Show when={S.view() === "radio"}>
          <RadioView search={() => openSearch(true)} />
        </Show>
        <Show when={S.view() === "history"}>
          <section class="history">
            <p>
              Completed songs, skips and stopped sessions are stored on this
              computer.
            </p>
            <For each={history()}>
              {(row) => (
                <div class="history-row">
                  <div>
                    <strong>{row.name}</strong>
                    <span>{row.artists}</span>
                  </div>
                  <span>{new Date(row.started_at).toLocaleString()}</span>
                  <span>{S.formatTime(row.played_ms)}</span>
                  <span class="reason">{row.end_reason}</span>
                </div>
              )}
            </For>
            <Show when={!history().length}>
              <div class="empty">
                Your history appears after a song ends or you close the player.
              </div>
            </Show>
            <button
              class="ghost"
              onClick={() =>
                void S.guarded(async () => setHistory(await S.rpc("history")))
              }
            >
              Refresh history
            </button>
          </section>
        </Show>
        <Show when={S.view() === "settings"}>
          <section class="settings">
            <h2>Your player</h2>
            <p>{S.status()}</p>
            <Show when={S.signedIn() && renewalDays() !== null}><p class="muted">Connection renewal reminder in {renewalDays()} days. This is based on your last sign-in date; it does not check token expiry.</p></Show>
            <button disabled={S.offline()} onClick={() => void S.guarded(player.reconnect)}>
              Reconnect player
            </button>
            <button disabled={S.offline()} onClick={signIn}>Renew Spotify connection</button>
            <button disabled={S.offline()}
              onClick={() =>
                void S.guarded(async () => {
                  await player.disconnect();
                  await S.rpc("logout");
                  S.setSignedIn(false);
                  S.setStatus("Signed out");
                })
              }
            >
              Sign out
            </button>
            <h3>Keyboard shortcuts</h3>
            <dl class="shortcuts">
              <For each={shortcuts}>
                {([keys, label]) => (
                  <>
                    <dt>{label}</dt>
                    <dd>
                      <For each={keys.split(" ")}>{(k) => <kbd>{k}</kbd>}</For>
                    </dd>
                  </>
                )}
              </For>
            </dl>
            <WindowsSettings />
            <p class="muted">
              Library, search and song / artist radio.
            </p>
          </section>
        </Show>
      </main>
      <div class="now-playing">
        <div class="now-track">
          <button
            class="now-thumb"
            aria-label="Open Now Playing"
            onClick={() => S.navigate("now")}
          >
            <Show
              when={art()}
              fallback={<div class="art-placeholder"><Icon name="music" size={20} /></div>}
            >
              <img src={art()!} alt="" />
            </Show>
          </button>
          <div>
            <button
              class="track-link"
              disabled={!current()}
              onClick={() =>
                void S.guarded(() => S.rpc("open_track", { id: current()!.id }))
              }
            >
              {current()?.name ?? "Nothing playing"}
            </button>
            <span>{current()?.artists ?? "Pick a song to begin"}</span>
          </div>
          <button
            class="icon-button like"
            classList={{ enabled: S.liked() }}
            disabled={!current() || !S.signedIn()}
            aria-label={S.liked() ? "Remove from liked songs" : "Like song"}
            onClick={() => void like()}
          >
            <Icon name={S.liked() ? "heartFilled" : "heart"} size={17} />
          </button>
        </div>
        <div class="transport">
          <div class="transport-buttons">
            <button
              class="icon-button"
              classList={{ enabled: S.queue().shuffle }}
              aria-label="Shuffle"
              aria-pressed={S.queue().shuffle}
              title="Shuffle · Ctrl S"
              disabled={playbackMode().mode !== "local"}
              onClick={() => void action("shuffle")}
            >
              <Icon name="shuffle" size={16} />
            </button>
            <button
              class="icon-button"
              aria-label="Previous track"
              disabled={!S.active()}
              onClick={() => void S.guarded(() => player.step("previous"))}
            >
              <Icon name="prev" size={18} />
            </button>
            <button
              class="play-button"
              aria-label={S.paused() ? "Play" : "Pause"}
              disabled={!current() || !S.ready()}
              onClick={() => void S.guarded(player.toggle)}
            >
              <Icon name={S.paused() ? "play" : "pause"} size={16} />
            </button>
            <button
              class="icon-button"
              aria-label="Next track"
              disabled={!S.active()}
              onClick={() => void S.guarded(() => player.step("next"))}
            >
              <Icon name="next" size={18} />
            </button>
            <button
              class="icon-button repeat"
              classList={{ enabled: S.queue().repeat !== "off" }}
              aria-label={`Repeat ${S.queue().repeat}`}
              title="Repeat · Ctrl T"
              disabled={playbackMode().mode !== "local"}
              onClick={() => void action("repeat")}
            >
              <Icon name="repeat" size={16} />
              <Show when={S.queue().repeat === "one"}>
                <b>1</b>
              </Show>
            </button>
          </div>
          <div class="progress">
            <span>{S.formatTime(scrub() ?? S.position())}</span>
            <input
              type="range"
              aria-label="Playback position"
              min={0}
              max={current()?.duration_ms || 1}
              value={scrub() ?? S.position()}
              style={{
                "--fill": `${(100 * (scrub() ?? S.position())) / (current()?.duration_ms || 1)}%`,
              }}
              disabled={!S.active()}
              onInput={(e) => setScrub(Number(e.currentTarget.value))}
              onChange={(e) => {
                const ms = Number(e.currentTarget.value);
                setScrub(null);
                void S.guarded(() => player.seek(ms));
              }}
            />
            <span>{S.formatTime(current()?.duration_ms ?? 0)}</span>
          </div>
        </div>
        <div class="volume">
          <button
            class="icon-button"
            aria-label="Mini player"
            title="Mini player · Ctrl M"
            onClick={() => void S.guarded(() => toggleMini(true))}
          >
            <Icon name="mini" size={16} />
          </button>
          <label class="sleep" classList={{ enabled: sleepChoice() !== "off" }} title="Sleep timer">
            <Icon name="moon" size={15} />
            <select
              aria-label="Sleep timer"
              value={sleepChoice()}
              onChange={(e) => {
                const choice = e.currentTarget.value;
                setSleepChoice(choice);
                setSleep(sleepFrom(choice, Date.now(), S.observedTrack()?.id ?? null));
              }}
            >
              <option value="off">Sleep off</option>
              <option value="track">End of track</option>
              <option value="15">15 min</option>
              <option value="30">30 min</option>
              <option value="60">60 min</option>
            </select>
          </label>
          <button
            class="icon-button"
            onClick={() =>
              void S.guarded(() => player.changeVolume(S.volume() ? 0 : 0.5))
            }
            aria-label={S.volume() ? "Mute" : "Unmute"}
          >
            <Icon name={S.volume() ? "volume" : "mute"} size={17} />
          </button>
          <input
            aria-label="Volume"
            type="range"
            min={0}
            max={1}
            step={0.01}
            value={S.volume()}
            style={{ "--fill": `${S.volume() * 100}%` }}
            onInput={(e) => S.setVolume(Number(e.currentTarget.value))}
            onChange={(e) =>
              void S.guarded(() =>
                player.changeVolume(Number(e.currentTarget.value)),
              )
            }
          />
        </div>
      </div>
      <Show when={palette()}>
        <div
          class="modal-backdrop"
          onClick={(e) => {
            if (e.target === e.currentTarget) setPalette(false);
          }}
        >
          <section
            class="modal"
            role="dialog"
            aria-modal="true"
            aria-labelledby="add-title"
          >
            <button
              class="close icon-button"
              aria-label="Close"
              onClick={() => setPalette(false)}
            >
              <Icon name="x" size={16} />
            </button>
            <h2 id="add-title">Add to your queue</h2>
            <p>
              Paste Spotify track links, one per line, or a single album link.
            </p>
            <textarea
              ref={paste}
              value={input()}
              onInput={(e) => setInput(e.currentTarget.value)}
              placeholder="https://open.spotify.com/track/…"
              aria-label="Spotify links"
            />
            <div class="modal-actions">
              <button
                class="ghost"
                disabled={S.busy() || !S.signedIn()}
                onClick={() => void load("enqueue")}
              >
                Add to queue
              </button>
              <button
                class="ghost"
                disabled={S.busy() || !S.signedIn()}
                onClick={() => void load("next")}
              >
                Play next
              </button>
              <button
                class="primary"
                disabled={S.busy() || !S.ready()}
                onClick={() => void load("replace")}
              >
                {S.busy() ? "Loading…" : "Transfer here & play"}
              </button>
            </div>
            <small>
              Playback stays on your current device until you choose Play.
            </small>
          </section>
        </div>
      </Show>
      <Show when={S.debug()}>
        <div class="debug">
          <strong>Diagnostics</strong>
          <pre>{JSON.stringify(diagnostics(), null, 2)}</pre>
          <button
            onClick={() =>
              void S.guarded(async () =>
                setDiagnostics(await S.rpc("diagnostics")),
              )
            }
          >
            Refresh
          </button>
        </div>
      </Show>
    </div>
    </Show>
  );
}
document.addEventListener("visibilitychange", () =>
  document.documentElement.classList.toggle("window-hidden", document.hidden),
);
render(() => <App />, document.getElementById("root")!);

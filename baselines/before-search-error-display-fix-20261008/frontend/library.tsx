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
import * as S from "./state";
import * as player from "./player/sdk";
import { startRadio } from "./radio";
import { AddQueueButton, addToQueue } from "./queue-actions";
export type Card = {
  id: string;
  kind: string;
  name: string;
  subtitle?: string;
  image?: string;
  track?: S.Track;
  readable?: boolean;
  group?: string;
};
type Snapshot = { playlists: Card[]; albums: Card[]; liked: number };
type Collection = {
  header: { name: string; readable: boolean; image?: string };
  tracks: S.Track[];
};
export const [destination, setDestination] = createSignal<Card | null>(null);
import { playbackMode } from "./state";
export { playbackMode, setPlaybackMode } from "./state";
export const [librarySnapshot, setLibrarySnapshot] = createSignal<Snapshot>({
  playlists: [],
  albums: [],
  liked: 0,
});
export async function refreshLibrary() {
  setLibrarySnapshot(await S.rpc<Snapshot>("library_snapshot"));
  requestAnimationFrame(() => S.mark("cached_library", performance.now()));
}
export function openCard(card: Card) {
  setDestination(card);
  S.setView(card.kind === "artist" ? "artist" : "collection");
}
async function playTracks(ids: string[], mode = "replace") {
  if (mode === "replace") await player.activate();
  await S.rpc("play_cached_tracks", { ids, mode });
  S.navigate("queue");
}
export function SearchPalette(props: { close: () => void; radioSeed?: boolean }) {
  const [query, setQuery] = createSignal("");
  const [local, setLocal] = createSignal<Card[]>([]);
  const [remote, setRemote] = createSignal<Record<string, Card[]>>({});
  const [selected, setSelected] = createSignal(0);
  const [pending, setPending] = createSignal(false);
  const [failure, setFailure] = createSignal("");
  let generation = 0,
    input!: HTMLInputElement,
    scroll!: HTMLDivElement;
  const results = createMemo(() => [
    ...local().map((c) => ({ ...c, group: "Your library" })),
    ...(["tracks", "artists", "albums", "playlists"] as const).flatMap((k) =>
      (remote()[k] ?? []).map((c) => ({
        ...c,
        group: k[0].toUpperCase() + k.slice(1),
      })),
    ),
  ].filter(c => !props.radioSeed || c.kind === "track" || c.kind === "artist"));
  async function change(value: string) {
    setQuery(value);
    const gen = ++generation;
    setSelected(0);
    setRemote({});
    setLocal([]);
    setFailure("");
    setPending(false);
    if (value.trim().length < 2) return;
    try {
      const rows = await S.rpc<Card[]>("local_search", { query: value });
      if (gen === generation) setLocal(rows);
    } catch (e) {
      if (gen === generation) setFailure(String(e));
    }
  }
  async function searchRemote() {
    const value = query().trim();
    if (S.offline() || pending() || value.length < 2) return;
    const gen = generation;
    setPending(true);
    setFailure("");
    try {
      const rows = await S.rpc<Record<string, Card[]>>("search", { query: value });
      if (gen === generation) {
        setRemote(rows);
        S.mark("search_results", performance.now());
      }
    } catch (e) {
      if (gen === generation) setFailure(e instanceof Error ? e.message : String(e));
    } finally {
      if (gen === generation) setPending(false);
    }
  }
  async function choose(card: Card, append = false) {
    // Close before waiting so global connection/rate-limit errors remain visible.
    props.close();
    if (props.radioSeed) {
      await startRadio(card.kind, card.id);
      return;
    }
    if (card.kind === "track") {
      if (append) { await addToQueue(card.id, card.name); return; }
      const rows = results().filter(
        (c) => c.group === card.group && c.kind === "track",
      );
      const i = rows.findIndex((c) => c.id === card.id);
      await playTracks(
        append ? [card.id] : rows.slice(Math.max(0, i)).map((c) => c.id),
        append ? "append" : "replace",
      );
    } else if (!append) openCard(card);
    props.close();
  }
  function keys(e: KeyboardEvent) {
    if ((e.target as HTMLElement).closest(".add-queue, .remote-search") && ["Enter", " ", "Tab"].includes(e.key)) return;
    if (e.key === "Enter" && (e.target as HTMLElement).closest(".close")) {
      props.close();
      e.preventDefault();
      e.stopImmediatePropagation();
      return;
    }
    if (e.ctrlKey && (e.key === "ArrowUp" || e.key === "ArrowDown")) {
      void S.guarded(() =>
        player.changeVolume(S.volume() + (e.key === "ArrowUp" ? 0.05 : -0.05)),
      );
    } else if (e.key === "Escape") {
      props.close();
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      setSelected(
        Math.max(
          0,
          Math.min(
            results().length - 1,
            selected() + (e.key === "ArrowDown" ? 1 : -1),
          ),
        ),
      );
    } else if (e.key === "Tab" && e.ctrlKey) {
      const rows = results();
      if (rows.length) {
        const groups = [...new Set(rows.map((c) => c.group))];
        const group = rows[selected()]?.group;
        const next =
          groups[
            (groups.indexOf(group ?? "") +
              (e.shiftKey ? groups.length - 1 : 1)) %
              groups.length
          ];
        setSelected(rows.findIndex((c) => c.group === next));
      }
      input.focus();
    } else if (e.key === "Enter") {
      const card = results()[selected()];
      if (e.ctrlKey && card && ["track","artist"].includes(card.kind)) { props.close(); void S.guarded(()=>startRadio(card.kind,card.id)); }
      else if (card) void S.guarded(() => choose(card, e.shiftKey));
      else void searchRemote();
    } else return;
    e.preventDefault();
    e.stopImmediatePropagation();
    scroll
      .querySelector(`[data-index="${selected()}"]`)
      ?.scrollIntoView({ block: "nearest" });
  }
  onMount(() => {
    input.focus();
    document.addEventListener("keydown", keys, true);
  });
  onCleanup(() => {
    generation++;
    document.removeEventListener("keydown", keys, true);
  });
  return (
    <div
      class="modal-backdrop"
      onClick={(e) => {
        if (e.target === e.currentTarget) props.close();
      }}
    >
      <section
        class="modal search-modal"
        role="dialog"
        aria-modal="true"
        aria-label={props.radioSeed ? "Choose a Radio seed" : "Search music"}
      >
        <button class="close" aria-label="Close search" onClick={props.close}>
          ×
        </button>
        <h2>{props.radioSeed ? "Choose a Radio seed" : "Search Spotify"}</h2>
        <Show when={S.error()}><p role="alert" class="error">{S.error()}</p></Show>
        <input
          ref={input}
          value={query()}
          onInput={(e) => void change(e.currentTarget.value)}
          placeholder={props.radioSeed ? "Tracks or artists" : "Tracks, artists, albums, playlists"}
          role="combobox"
          aria-expanded="true"
          aria-controls="search-results"
          aria-activedescendant={`search-${selected()}`}
        />
        <p>Your library updates as you type. Search Spotify for more results.</p>
        <button class="remote-search" disabled={S.offline() || pending() || query().trim().length < 2} onClick={() => void searchRemote()}>
          {pending() ? "Searching Spotify..." : "Search Spotify"}
        </button>
        <div
          ref={scroll}
          class="search-results"
          id="search-results"
          role="listbox"
        >
          <For each={results()}>
            {(card, i) => (
              <>
                <Show
                  when={i() === 0 || results()[i() - 1].group !== card.group}
                >
                  <h3>{card.group}</h3>
                </Show>
                <div class="search-result-row">
                <button
                  data-index={i()}
                  id={`search-${i()}`}
                  role="option"
                  aria-selected={selected() === i()}
                  classList={{ selected: selected() === i() }}
                  onMouseEnter={() => setSelected(i())}
                  onClick={() => void S.guarded(() => choose(card))}
                >
                  <Artwork url={card.image} />
                  <span>
                    {card.name}
                    <small>{card.subtitle}</small>
                  </span>
                  <small>{card.kind}</small>
                </button>
                <Show when={!props.radioSeed && card.kind === "track"}><AddQueueButton track={card}/></Show>
                </div>
              </>
            )}
          </For>
          <Show when={pending()}>
            <p role="status">Searching…</p>
          </Show>
          <Show when={failure()}>
            <p role="alert">{failure()}</p>
          </Show>
          <Show when={!pending() && !results().length}>
            <p>
              {query().trim().length < 2
                ? "Type at least two characters."
                : "No results."}
            </p>
          </Show>
        </div>
        <small>
          {props.radioSeed ? "Click or Enter to start Radio · ↑ ↓ select · Esc close" : "↑ ↓ select · Ctrl Tab next group · Enter play/open · Shift Enter queue · Ctrl Enter radio · Esc close"}
        </small>
      </section>
    </div>
  );
}
function Artwork(props: { url?: string | null }) {
  return (
    <Show
      when={props.url}
      fallback={<span class="artwork-placeholder">♪</span>}
    >
      <img
        class="list-artwork"
        src={props.url!}
        alt=""
        loading="lazy"
        decoding="async"
      />
    </Show>
  );
}
function VirtualCards(props: {
  rows: Card[];
  choose: (c: Card) => void;
  resetKey?: string;
}) {
  let scroll!: HTMLDivElement;
  const [selected, setSelected] = createSignal(0);
  const virtual = createVirtualizer({
    get count() {
      return props.rows.length;
    },
    getScrollElement: () => scroll,
    estimateSize: () => 64,
    overscan: 5,
    getItemKey: (i) => props.rows[i].kind + props.rows[i].id,
  });
  createEffect(() => {
    void props.resetKey;
    setSelected(0);
    queueMicrotask(() => virtual.scrollToIndex(0));
  });
  onMount(() => scroll.focus());
  function keys(e: KeyboardEvent) {
    if (e.ctrlKey || e.altKey || (e.target as HTMLElement).matches("input"))
      return;
    let n = selected();
    switch (e.key) {
      case "ArrowDown":
        n++;
        break;
      case "ArrowUp":
        n--;
        break;
      case "PageDown":
        n += 10;
        break;
      case "PageUp":
        n -= 10;
        break;
      case "Home":
        n = 0;
        break;
      case "End":
        n = props.rows.length - 1;
        break;
      case "Enter":
        if (props.rows[n]) props.choose(props.rows[n]);
        break;
      default:
        return;
    }
    n = Math.max(0, Math.min(props.rows.length - 1, n));
    setSelected(n);
    virtual.scrollToIndex(n);
    e.preventDefault();
  }
  return (
    <div
      ref={scroll}
      class="library-scroll"
      tabIndex={0}
      role="listbox"
      aria-label="Library collections"
      onKeyDown={keys}
    >
      <div
        style={{ height: `${virtual.getTotalSize()}px`, position: "relative" }}
      >
        <For each={virtual.getVirtualItems()}>
          {(item) => (
            <Show when={props.rows[item.index]}>
              {(_) => {
                const c = () => props.rows[item.index];
                return (
                  <button
                    role="option"
                    aria-selected={selected() === item.index}
                    class="library-row"
                    classList={{ selected: selected() === item.index }}
                    style={{
                      position: "absolute",
                      top: "0",
                      left: "0",
                      width: "100%",
                      height: "64px",
                      transform: `translateY(${item.start}px)`,
                    }}
                    onClick={() => {
                      setSelected(item.index);
                      props.choose(c());
                    }}
                  >
                    <Artwork url={c().image} />
                    <span>
                      {c().name}
                      <small>{c().subtitle ?? c().kind}</small>
                    </span>
                    <small>
                      {c().readable === false ? "Play only" : "Open"}
                    </small>
                  </button>
                );
              }}
            </Show>
          )}
        </For>
      </div>
    </div>
  );
}
export function LibraryBrowser() {
  const [filter, setFilter] = createSignal("");
  let input!: HTMLInputElement;
  const rows = createMemo(() =>
    [
      {
        id: "",
        kind: "liked",
        name: "Liked Songs",
        subtitle: `${librarySnapshot().liked} songs`,
      },
      ...librarySnapshot().playlists,
      ...librarySnapshot().albums,
    ].filter((c) =>
      `${c.name} ${c.subtitle}`.toLowerCase().includes(filter().toLowerCase()),
    ),
  );
  function keys(e: KeyboardEvent) {
    if (document.querySelector(".search-modal")) return;
    if (e.key === "Escape" && filter()) {
      setFilter("");
      input.blur();
      e.preventDefault();
      e.stopImmediatePropagation();
    }
    if (e.key === "/" && !(e.target as HTMLElement).matches("input,textarea")) {
      e.preventDefault();
      e.stopImmediatePropagation();
      input.focus();
    }
  }
  onMount(() => {
    document.addEventListener("keydown", keys, true);
  });
  onCleanup(() => document.removeEventListener("keydown", keys, true));
  return (
    <section class="library-view">
      <input
        ref={input}
        value={filter()}
        onInput={(e) => setFilter(e.currentTarget.value)}
        placeholder="Filter your library /"
        aria-label="Filter library"
      />
      <VirtualCards rows={rows()} choose={openCard} resetKey={filter()} />
      <Show
        when={
          !librarySnapshot().playlists.length &&
          !librarySnapshot().albums.length
        }
      >
        <p>Cached music appears here. Sign in to sync your library.</p>
      </Show>
    </section>
  );
}
export function CollectionView() {
  const [data, setData] = createSignal<Collection>({
    header: { name: destination()?.name ?? "Collection", readable: true },
    tracks: [],
  });
  const [filter, setFilter] = createSignal("");
  const [selected, setSelected] = createSignal(0);
  const [loading, setLoading] = createSignal(true);
  let input!: HTMLInputElement,
    scroll!: HTMLDivElement,
    alive = true;
  let unsubscribe: (() => void) | undefined;
  const rows = createMemo(() =>
    data()
      .tracks.map((track, index) => ({ track, index }))
      .filter((e) =>
        `${e.track.name} ${e.track.artists} ${e.track.album}`
          .toLowerCase()
          .includes(filter().toLowerCase()),
      ),
  );
  const virtual = createVirtualizer({
    get count() {
      return rows().length;
    },
    getScrollElement: () => scroll,
    estimateSize: () => 44,
    overscan: 5,
    getItemKey: (i) => rows()[i].index,
  });
  async function play(index = 0, mode = "replace") {
    const c = destination()!;
    await player.activate();
    if (!data().header.readable)
      await S.rpc("play_context", {
        id: c.id,
        name: c.name,
        shuffle: mode === "shuffle",
      });
    else
      await S.rpc("play_collection", {
        kind: c.kind,
        id: c.id,
        start: index,
        mode,
      });
    S.navigate("queue");
  }
  function keys(e: KeyboardEvent) {
    if (
      e.key === "Enter" &&
      (e.target as HTMLElement).closest("button") &&
      !e.ctrlKey &&
      !e.shiftKey
    )
      return;
    if (document.querySelector(".search-modal")) return;
    if (e.key === "Escape" && (e.target as HTMLElement).matches("input")) {
      setFilter("");
      input.blur();
      queueMicrotask(() => virtual.scrollToIndex(0));
      e.preventDefault();
      e.stopImmediatePropagation();
      return;
    }
    if (
      (e.ctrlKey && e.key !== "Enter") ||
      e.altKey ||
      (e.target as HTMLElement).matches("input,textarea")
    )
      return;
    let n = selected();
    switch (e.key) {
      case "/":
        input.focus();
        break;
      case "Escape":
        S.navigate("library");
        break;
      case "ArrowDown":
        n++;
        break;
      case "ArrowUp":
        n--;
        break;
      case "PageDown":
        n += 10;
        break;
      case "PageUp":
        n -= 10;
        break;
      case "Home":
        n = 0;
        break;
      case "End":
        n = rows().length - 1;
        break;
      case "Enter": {
        const row = rows()[n];
        if (!data().header.readable && !e.ctrlKey && !e.shiftKey) {
          void S.guarded(() => play());
          break;
        }
        if (e.ctrlKey && row) void S.guarded(()=>startRadio("track",row.track.id));
        else if (row)
          void S.guarded(() =>
            e.shiftKey ? addToQueue(row.track.id, row.track.name) : play(row.index),
          );
        break;
      }
      default:
        return;
    }
    setSelected(Math.max(0, Math.min(rows().length - 1, n)));
    virtual.scrollToIndex(selected());
    e.preventDefault();
    e.stopImmediatePropagation();
  }
  onMount(() => {
    scroll?.focus();
    document.addEventListener("keydown", keys, true);
    const c = destination()!;
    void S.guarded(async () => {
      const cached = await S.rpc<Collection>("collection_cached", {
        kind: c.kind,
        id: c.id,
      });
      if (alive) setData(cached);
      if (S.signedIn()) {
        unsubscribe = await listen(
          "library_updated",
          () =>
            void S.guarded(async () => {
              const fresh = await S.rpc<Collection>("collection", {
                kind: c.kind,
                id: c.id,
              });
              if (alive) setData(fresh);
            }),
        );
        if (!alive) unsubscribe();
      }
      try {
        const fresh = await S.rpc<Collection>("collection", {
          kind: c.kind,
          id: c.id,
        });
        if (alive) setData(fresh);
      } finally {
        if (alive) setLoading(false);
      }
    });
  });
  onCleanup(() => {
    alive = false;
    unsubscribe?.();
    document.removeEventListener("keydown", keys, true);
  });
  return (
    <section class="collection-view">
      <div class="collection-header">
        <Artwork url={destination()?.image} />
        <div>
          <h2>{destination()?.name ?? data().header.name}</h2>
          <p>
            {data().header.readable
              ? `${data().tracks.length} playable songs`
              : "Spotify playlist"}
          </p>
        </div>
        <button onClick={() => S.navigate("library")}>Back</button>
        <button disabled={!rows()[selected()] || !S.ready()} onClick={()=>void S.guarded(()=>startRadio("track",rows()[selected()].track.id))}>Radio from selection</button>
        <Show when={destination()?.id}>
          <button
            onClick={() =>
              void S.guarded(() =>
                S.rpc("open_resource", {
                  kind: destination()!.kind,
                  id: destination()!.id,
                }),
              )
            }
          >
            Open in Spotify
          </button>
        </Show>
        <button
          disabled={loading() && data().header.readable}
          onClick={() => void S.guarded(() => play())}
        >
          Play
        </button>
        <button
          disabled={loading() && data().header.readable}
          onClick={() => void S.guarded(() => play(0, "shuffle"))}
        >
          Shuffle
        </button>
      </div>
      <Show when={!data().header.readable}>
        <p>
          Track list unavailable (Spotify API restriction). Play or shuffle this
          Spotify playlist.
        </p>
      </Show>
      <Show when={data().header.readable}>
        <input
          ref={input}
          value={filter()}
          onInput={(e) => {
            setFilter(e.currentTarget.value);
            setSelected(0);
            queueMicrotask(() => virtual.scrollToIndex(0));
          }}
          placeholder="Filter songs /"
          aria-label="Filter songs"
        />
        <div
          ref={scroll}
          class="track-scroll collection-tracks"
          tabIndex={0}
          role="listbox"
          aria-label="Collection songs"
        >
          <div
            style={{
              height: `${virtual.getTotalSize()}px`,
              position: "relative",
            }}
          >
            <For each={virtual.getVirtualItems()}>
              {(item) => (
                <Show when={rows()[item.index]}>
                  <div
                    class="collection-row"
                    role="option"
                    aria-selected={selected() === item.index}
                    classList={{ selected: selected() === item.index }}
                    style={{
                      position: "absolute",
                      top: "0",
                      left: "0",
                      width: "100%",
                      height: "44px",
                      transform: `translateY(${item.start}px)`,
                    }}
                    onClick={() => setSelected(item.index)}
                    onDblClick={() =>
                      void S.guarded(() => play(rows()[item.index].index))
                    }
                  >
                    <Artwork url={rows()[item.index].track.image} />
                    <span>
                      {rows()[item.index].track.name}
                      <small>{rows()[item.index].track.artists}</small>
                    </span>
                    <span>{rows()[item.index].track.album}</span>
                    <small>
                      {S.formatTime(rows()[item.index].track.duration_ms)}
                    </small>
                    <AddQueueButton track={rows()[item.index].track}/>
                  </div>
                </Show>
              )}
            </For>
          </div>
        </div>
        <Show when={!rows().length}>
          <p>
            {loading() ? "Loading collection…" : "No playable songs match."}
          </p>
        </Show>
      </Show>
    </section>
  );
}
export function ArtistView() {
  const [data, setData] = createSignal<{ artist: Card; albums: Card[] } | null>(
    null,
  );
  let alive = true;
  onMount(() => {
    void S.guarded(async () => {
      const v = await S.rpc<{ artist: Card; albums: Card[] }>("artist", {
        id: destination()!.id,
      });
      if (alive) setData(v);
    });
  });
  onCleanup(() => (alive = false));
  return (
    <section class="library-view">
      <div class="collection-header">
        <h2>{destination()?.name}</h2>
        <button disabled={!S.ready()} onClick={()=>void S.guarded(()=>startRadio("artist",destination()!.id))}>Start artist radio</button>
        <button onClick={() => S.navigate("library")}>Back</button>
        <button
          onClick={() =>
            void S.guarded(() =>
              S.rpc("open_resource", { kind: "artist", id: destination()!.id }),
            )
          }
        >
          Open in Spotify
        </button>
      </div>
      <Show when={data()} fallback={<p>Loading artist albums…</p>}>
        <VirtualCards rows={data()!.albums} choose={openCard} />
      </Show>
    </section>
  );
}
export function ExternalQueue() {
  const [tracks, setTracks] = createSignal<S.Track[]>([]);
  onMount(
    () =>
      void S.guarded(async () =>
        setTracks(await S.rpc<S.Track[]>("external_queue")),
      ),
  );
  return (
    <section>
      <h2>Playing from {playbackMode().name}</h2>
      <p>Spotify controls this queue. Upcoming songs are read-only.</p>
      <div class="external-scroll">
        <For each={tracks()}>
          {(t) => (
            <div class="collection-row">
              <Artwork url={t.image} />
              <span>
                {t.name}
                <small>{t.artists}</small>
              </span>
              <span>{t.album}</span>
              <small>{S.formatTime(t.duration_ms)}</small>
            </div>
          )}
        </For>
      </div>
    </section>
  );
}

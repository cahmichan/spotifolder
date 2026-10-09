import { setQueue, type Entry } from "./state";
import { setLibrarySnapshot } from "./library";
let sample: Entry[] = [];
// Development-only fixture. It never reaches native IPC or the production build.
export function loadLayoutSample() {
  const names = [
    "Planet Telex",
    "The Bends",
    "High and Dry",
    "Fake Plastic Trees",
    "Bones",
    "(Nice Dream)",
    "Just",
    "My Iron Lung",
    "Bullet Proof … I Wish I Was",
    "Black Star",
    "Sulk",
    "Street Spirit (Fade Out)",
  ];
  const rows: Entry[] = Array.from({ length: 10001 }, (_, i) => ({
    key: i + 1,
    track: {
      id: String(i).padStart(22, "0"),
      name: names[i % names.length],
      artists: "Radiohead",
      artist_id: "",
      album: "The Bends",
      album_id: null,
      image: null,
      duration_ms: 240000,
      isrc: null,
    },
  }));
  setQueue({
    current: rows[0],
    upcoming: rows.slice(1),
    history: [],
    shuffle: false,
    repeat: "off",
    dirty: false,
  });
  sample = rows;
  setLibrarySnapshot({
    liked: 10000,
    playlists: Array.from({ length: 1500 }, (_, i) => ({
      id: String(i).padStart(22, "0"),
      kind: "playlist",
      name: `Playlist ${i + 1}`,
      readable: i !== 1,
      subtitle: i === 1 ? "Followed playlist" : "Your playlist",
    })),
    albums: Array.from({ length: 1500 }, (_, i) => ({
      id: String(i).padStart(22, "0"),
      kind: "album",
      name: `Album ${i + 1}`,
      subtitle: "Radiohead",
    })),
  });
}
// Only read commands are simulated; browser fixtures cannot control playback or change data.
export async function readFixture(
  command: string,
  args: Record<string, unknown>,
): Promise<unknown> {
  const query = String(args.query ?? "").toLowerCase();
  const matches = () =>
    sample
      .filter((e) =>
        `${e.track.name} ${e.track.artists}`.toLowerCase().includes(query),
      )
      .slice(0, 10)
      .map((e) => ({
        kind: "track",
        id: e.track.id,
        name: e.track.name,
        subtitle: e.track.artists,
        track: e.track,
      }));
  if (command === "radio_snapshot") return { state:"idle",session:null,seed:null,adventurousness:0.5,avoid_recent:true,allow_seed_artist:true,message:null,metrics:{} };
  if (command === "windows_preferences") return {media_keys:false,start_with_windows:false,notice:null};
  if (command === "local_search") return matches();
  if (command === "search") {
    await new Promise((resolve) =>
      setTimeout(resolve, query === "slow" ? 350 : 30),
    );
    return {
      tracks: matches(),
      artists: [
        { kind: "artist", id: "1234567890123456789012", name: "Radiohead" },
      ],
      albums: [
        { kind: "album", id: "1234567890123456789013", name: "The Bends" },
      ],
      playlists: [
        {
          kind: "playlist",
          id: "1234567890123456789014",
          name: "Radiohead favourites",
        },
      ],
    };
  }
  if (command === "collection_cached" || command === "collection")
    return {
      header: {
        name: "Layout fixture",
        readable: args.id !== "0000000000000000000001",
      },
      tracks:
        args.id === "0000000000000000000001" ? [] : sample.map((e) => e.track),
    };
  if (command === "artist")
    return {
      artist: { name: "Radiohead" },
      albums: [
        { kind: "album", id: "1234567890123456789013", name: "The Bends" },
      ],
    };
  if (command === "open_resource") return;
  throw new Error(
    "Open the Windows app to use Spotify. This preview only tests layout and read interactions.",
  );
}

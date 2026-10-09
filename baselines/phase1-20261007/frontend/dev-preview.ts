import { setQueue, type Entry } from "./state";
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
}

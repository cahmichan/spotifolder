import type { JSX } from "solid-js";

const paths: Record<string, () => JSX.Element> = {
  search: () => <><circle cx="11" cy="11" r="7" /><path d="m20 20-3.5-3.5" /></>,
  library: () => <><path d="M4 4v16" /><path d="M9 4v16" /><path d="m14 4.5 5 15" /></>,
  queue: () => <><path d="M4 6h16" /><path d="M4 12h10" /><path d="M4 18h10" /><path d="m17 14 4 3-4 3z" fill="currentColor" /></>,
  radio: () => <><circle cx="12" cy="12" r="2" /><path d="M16.2 7.8a6 6 0 0 1 0 8.4" /><path d="M7.8 16.2a6 6 0 0 1 0-8.4" /><path d="M19.1 4.9a10 10 0 0 1 0 14.2" /><path d="M4.9 19.1a10 10 0 0 1 0-14.2" /></>,
  history: () => <><path d="M3 12a9 9 0 1 0 3-6.7L3 8" /><path d="M3 3v5h5" /><path d="M12 7v5l3 2" /></>,
  disc: () => <><circle cx="12" cy="12" r="9" /><circle cx="12" cy="12" r="2.5" /></>,
  settings: () => <><path d="M4 6h10" /><path d="M18 6h2" /><circle cx="16" cy="6" r="2" /><path d="M4 12h2" /><path d="M10 12h10" /><circle cx="8" cy="12" r="2" /><path d="M4 18h12" /><circle cx="18" cy="18" r="2" /></>,
  plus: () => <><path d="M12 5v14" /><path d="M5 12h14" /></>,
  x: () => <><path d="M6 6l12 12" /><path d="M18 6 6 18" /></>,
  up: () => <path d="m6 15 6-6 6 6" />,
  down: () => <path d="m6 9 6 6 6-6" />,
  top: () => <><path d="M5 4h14" /><path d="m7 14 5-5 5 5" /><path d="M12 9v11" /></>,
  back: () => <path d="m15 18-6-6 6-6" />,
  music: () => <><path d="M9 18V5l12-2v13" /><circle cx="6" cy="18" r="3" /><circle cx="18" cy="16" r="3" /></>,
  heart: () => <path d="M12 20s-7-4.4-9.2-8.6C1.2 8.3 3 4.5 6.6 4.5c2.2 0 3.6 1.3 5.4 3.3 1.8-2 3.2-3.3 5.4-3.3 3.6 0 5.4 3.8 3.8 6.9C19 15.6 12 20 12 20z" />,
  shuffle: () => <><path d="M16 3h5v5" /><path d="M4 20 21 3" /><path d="M21 16v5h-5" /><path d="m15 15 6 6" /><path d="M4 4l5 5" /></>,
  repeat: () => <><path d="m17 2 4 4-4 4" /><path d="M3 11v-1a4 4 0 0 1 4-4h14" /><path d="m7 22-4-4 4-4" /><path d="M21 13v1a4 4 0 0 1-4 4H3" /></>,
  volume: () => <><path d="M11 5 6 9H2v6h4l5 4z" fill="currentColor" /><path d="M15.5 8.5a5 5 0 0 1 0 7" /><path d="M19 5a10 10 0 0 1 0 14" /></>,
  mute: () => <><path d="M11 5 6 9H2v6h4l5 4z" fill="currentColor" /><path d="m22 9-6 6" /><path d="m16 9 6 6" /></>,
  moon: () => <path d="M20 14.5A8 8 0 1 1 9.5 4a6.5 6.5 0 0 0 10.5 10.5z" />,
  mini: () => <><rect x="3" y="5" width="18" height="14" rx="2" /><rect x="12" y="12" width="6" height="4" rx="1" fill="currentColor" /></>,
  expand: () => <><path d="M14 4h6v6" /><path d="m20 4-7 7" /><path d="M10 20H4v-6" /><path d="m4 20 7-7" /></>,
  link: () => <><path d="M10 14a5 5 0 0 0 7 0l3-3a5 5 0 0 0-7-7l-1 1" /><path d="M14 10a5 5 0 0 0-7 0l-3 3a5 5 0 0 0 7 7l1-1" /></>,
};

const filled: Record<string, () => JSX.Element> = {
  play: () => <path d="M7 4.5v15a1 1 0 0 0 1.5.86l12.4-7.5a1 1 0 0 0 0-1.72L8.5 3.64A1 1 0 0 0 7 4.5z" />,
  pause: () => <><rect x="5.5" y="4" width="4.5" height="16" rx="1.2" /><rect x="14" y="4" width="4.5" height="16" rx="1.2" /></>,
  prev: () => <><path d="M18.5 5.2v13.6a.8.8 0 0 1-1.25.66L7.5 12.66a.8.8 0 0 1 0-1.32l9.75-6.8a.8.8 0 0 1 1.25.66z" /><rect x="4.5" y="4.5" width="2.5" height="15" rx="1" /></>,
  next: () => <><path d="M5.5 5.2v13.6a.8.8 0 0 0 1.25.66l9.75-6.8a.8.8 0 0 0 0-1.32l-9.75-6.8A.8.8 0 0 0 5.5 5.2z" /><rect x="17" y="4.5" width="2.5" height="15" rx="1" /></>,
  heartFilled: () => <path d="M12 20s-7-4.4-9.2-8.6C1.2 8.3 3 4.5 6.6 4.5c2.2 0 3.6 1.3 5.4 3.3 1.8-2 3.2-3.3 5.4-3.3 3.6 0 5.4 3.8 3.8 6.9C19 15.6 12 20 12 20z" />,
};

export type IconName = keyof typeof paths | keyof typeof filled;

export function Icon(props: { name: IconName; size?: number }) {
  const solid = () => props.name in filled;
  return (
    <svg
      class="icon"
      width={props.size ?? 18}
      height={props.size ?? 18}
      viewBox="0 0 24 24"
      fill={solid() ? "currentColor" : "none"}
      stroke={solid() ? "none" : "currentColor"}
      stroke-width="1.75"
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden="true"
    >
      {solid() ? filled[props.name]() : paths[props.name]()}
    </svg>
  );
}

import { invoke, isTauri } from '@tauri-apps/api/core';
import './style.css';

type Track = { uri: string; id: string; name: string; artists: {name: string}[] };
type PlayerState = { paused: boolean; loading?: boolean; position: number; duration: number; track_window: {current_track: Track} };
type Player = {
  connect(): Promise<boolean>; disconnect(): void; activateElement(): Promise<void>;
  addListener(event: string, fn: (data: any) => void): boolean;
  pause(): Promise<void>; resume(): Promise<void>; nextTrack(): Promise<void>; previousTrack(): Promise<void>;
  seek(ms: number): Promise<void>; setVolume(volume: number): Promise<void>; getCurrentState(): Promise<PlayerState | null>;
};
declare global { interface Window { onSpotifyWebPlaybackSDKReady: () => void; Spotify: { Player: new(options: object) => Player } } }
const element = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const status = element('status'); const events = element('events');
let player: Player | null = null; let device: string | null = null;
let state: PlayerState | null = null; let windowUris: string[] = [];
let startedPlay: number | null = null; let lastTrack = ''; let hiddenAt = 0;
let reconnecting = false; let loaded: Promise<void> | null = null;
let readyWaiters: ((id: string) => void)[] = [];
let lastEvent = 0; let actionStart: {kind:string; at:number} | null = null;
let positionAt = 0; let progressFrame = 0; let scrubbing = false;
function showPosition(ms: number) {
  const position = Math.max(0, Math.min(ms, state?.duration ?? ms));
  element<HTMLInputElement>('seek').value = String(position);
  element('position').textContent = `${Math.floor(position/60000)}:${String(Math.floor(position/1000)%60).padStart(2,'0')}`;
}
function updateProgress() {
  progressFrame = 0;
  if (!state || document.hidden) return;
  if (!scrubbing) showPosition(state.position + (!state.paused && !state.loading ? performance.now() - positionAt : 0));
  if (!state.paused && !state.loading) progressFrame = requestAnimationFrame(updateProgress);
}
function restartProgress() {
  if (progressFrame) cancelAnimationFrame(progressFrame);
  progressFrame = 0;
  updateProgress();
}

function safeMessage(error: unknown): string {
  return String(error).replace(/https?:\/\/\S+/g, '[URL]').replace(/Bearer\s+\S+/gi, '[redacted]').slice(0, 400);
}
function log(kind: string, detail: string) {
  const safe = safeMessage(detail);
  const line = `${new Date().toLocaleTimeString()}  ${kind}  ${safe}`;
  events.textContent = (events.textContent + '\n' + line).split('\n').slice(-150).join('\n');
  events.scrollTop = events.scrollHeight;
  if (isTauri()) void invoke('probe_event', {kind, detail: safe}).catch(() => {});
}
async function guarded(action: () => Promise<unknown>) {
  try { await action(); } catch (error) { const message = safeMessage(error); status.textContent = message; log('sdk_error', message); }
}
function trackUris(): string[] {
  const values = element<HTMLTextAreaElement>('uris').value.trim().split(/\s+/).filter(Boolean).map(value => {
    const match = value.match(/^spotify:track:([A-Za-z0-9]{22})$/) || value.match(/^https:\/\/open\.spotify\.com\/(?:intl-[^/]+\/)?track\/([A-Za-z0-9]{22})(?:\?.*)?$/);
    if (!match) throw new Error('Paste Spotify track links or spotify:track: URIs.');
    return `spotify:track:${match[1]}`;
  });
  if (values.length < 1 || values.length > 3) throw new Error('Enter one to three tracks.');
  return values;
}
function loadSdk(): Promise<void> {
  if (loaded) return loaded;
  loaded = new Promise<void>((resolve, reject) => {
    const timeout = setTimeout(() => { loaded = null; reject(new Error('Spotify SDK did not load within 15 seconds.')); }, 15000);
    window.onSpotifyWebPlaybackSDKReady = () => { clearTimeout(timeout); resolve(); };
    const script = document.createElement('script'); script.src = 'https://sdk.scdn.co/spotify-player.js';
    script.onerror = () => { clearTimeout(timeout); script.remove(); loaded = null; reject(new Error('Spotify SDK script failed to load.')); };
    document.head.append(script);
  });
  return loaded;
}
async function connect(): Promise<void> {
  if (device) return;
  await invoke('access_token');
  await loadSdk();
  if (!player) {
    player = new window.Spotify.Player({name: 'Spotifolder Phase 0', volume: Number(element<HTMLInputElement>('volume').value),
      getOAuthToken: (callback: (token:string)=>void) => { void invoke<string>('access_token').then(callback).catch(error => { status.textContent = safeMessage(error); log('sdk_error', 'Token refresh failed; sign in again.'); }); }
    });
    for (const kind of ['initialization_error','authentication_error','account_error','playback_error']) {
      player.addListener(kind, ({message}: {message:string}) => { log('sdk_error', `${kind}: ${message}`); status.textContent = safeMessage(message); });
    }
    player.addListener('ready', ({device_id}: {device_id:string}) => {
      device = device_id; status.textContent = 'Player ready';
      log('sdk_ready', `ready at ${Math.round(performance.now())} ms; device available`);
      readyWaiters.splice(0).forEach(fn => fn(device_id));
    });
    player.addListener('not_ready', () => { device = null; status.textContent = 'Device unavailable'; void guarded(reconnect); });
    player.addListener('autoplay_failed', () => { status.textContent = 'Click Resume to allow audio'; log('sdk_error','autoplay_failed'); });
    player.addListener('player_state_changed', (next: PlayerState | null) => {
      state = next;
      positionAt = performance.now();
      restartProgress();
      if (!next) { status.textContent = 'Player inactive; transfer here to play'; log('state', 'inactive'); return; }
      const track = next.track_window.current_track;
      element('now').textContent = `${track.name} · ${track.artists.map(a=>a.name).join(', ')}`;
      element<HTMLInputElement>('seek').max = String(next.duration);
      if (!scrubbing) showPosition(next.position);
      if (startedPlay !== null && !next.paused && next.position > 0) { log('play_latency', `${Math.round(performance.now()-startedPlay)} ms to playing event`); startedPlay = null; }
      if (actionStart) { log('action_latency', `${actionStart.kind}: ${Math.round(performance.now()-actionStart.at)} ms to next state event (verify effect)`); actionStart = null; }
      const changed = track.uri !== lastTrack;
      if (changed || performance.now()-lastEvent>=250) { log('state', JSON.stringify({uri:track.uri,position:next.position,duration:next.duration,paused:next.paused,track_changed:changed})); lastEvent=performance.now(); }
      lastTrack = track.uri;
    });
  }
  const ready = new Promise<string>((resolve, reject) => {
    const waiter = (id:string) => { clearTimeout(timeout); resolve(id); };
    const timeout = setTimeout(() => { readyWaiters = readyWaiters.filter(fn=>fn!==waiter); reject(new Error('Device not ready within 10 seconds.')); },10000);
    readyWaiters.push(waiter);
  });
  const accepted = await player.connect();
  if (!accepted) { log('connection','SDK connect returned false'); }
  await ready;
}
async function play() {
  const uris = trackUris();
  await connect(); await player!.activateElement();
  windowUris = uris; startedPlay = performance.now();
  await invoke('play',{device,uris,position:0,offset:0});
  status.textContent = 'Playback requested';
}
async function reissue() {
  const current = await player?.getCurrentState();
  if (!current || !device) throw new Error('Start playback first.');
  const offset = windowUris.indexOf(current.track_window.current_track.uri);
  if (offset<0) throw new Error('Current track is outside the test window.');
  startedPlay=performance.now();
  log('reissue', `requested at ${current.position} ms, offset ${offset}; measure audible gap separately`);
  await invoke('play',{device,uris:windowUris,position:current.position,offset});
}
async function reconnect() {
  if (reconnecting || !player || !navigator.onLine) return;
  reconnecting=true;
  const prior = state; const offset = prior ? windowUris.indexOf(prior.track_window.current_track.uri) : -1;
  try {
    player.disconnect(); device=null; await connect();
    if (prior && !prior.paused && offset>=0) { await invoke('play',{device,uris:windowUris,position:prior.position,offset}); }
    log('watchdog','Reconnected; verify audio continuity and state.');
  } finally {reconnecting=false;}
}
async function control(kind: string, fn: (p: Player)=>Promise<void>) {
  if (!player || !device) throw new Error('Connect the player first.');
  actionStart={kind,at:performance.now()}; await player.activateElement(); await fn(player);
}
function bind(id:string,action:()=>Promise<unknown>) {element<HTMLButtonElement>(id).onclick=()=>{void guarded(action);};}
bind('login',async()=>{status.textContent='Complete login in your browser…';await invoke('login');status.textContent='Signed in';await connect();});
bind('connect',connect);bind('reconnect',reconnect);
bind('logout',async()=>{player?.disconnect();device=null;state=null;restartProgress();await invoke('logout');status.textContent='Signed out';});
bind('play',play);bind('reissue',reissue);
bind('pause',()=>control('pause',p=>p.pause()));bind('resume',()=>control('resume',p=>p.resume()));
bind('next',()=>control('next',p=>p.nextTrack()));bind('previous',()=>control('previous',p=>p.previousTrack()));
element<HTMLInputElement>('seek').oninput=()=>{
  scrubbing=true;
  const value=Number(element<HTMLInputElement>('seek').value);
  element('position').textContent=`${Math.floor(value/60000)}:${String(Math.floor(value/1000)%60).padStart(2,'0')}`;
};
element<HTMLInputElement>('seek').onchange=()=>{
  const position=Number(element<HTMLInputElement>('seek').value);
  scrubbing=false;
  void guarded(()=>control('seek',p=>p.seek(position)));
};
element<HTMLInputElement>('volume').onchange=()=>void guarded(()=>control('volume',p=>p.setVolume(Number(element<HTMLInputElement>('volume').value))));
element('clear').onclick=()=>{events.textContent='';};
element('spotify-link').onclick=(e)=>{e.preventDefault();if(state)void guarded(()=>invoke('open_track',{id:state!.track_window.current_track.id}));};
document.addEventListener('securitypolicyviolation',event=>log('csp',`${event.violatedDirective}: ${event.blockedURI.split('?')[0]}`));
document.addEventListener('contextmenu',e=>e.preventDefault());
document.addEventListener('keydown',e=>{
  if ((e.target as HTMLElement).matches('input,textarea')) return;
  if (e.code==='Space') {e.preventDefault();void guarded(()=>control('toggle',p=>state?.paused?p.resume():p.pause()));}
  if(e.ctrlKey && e.key==='ArrowRight'){e.preventDefault();void guarded(()=>control('next',p=>p.nextTrack()));}
  if(e.ctrlKey && e.key==='ArrowLeft'){e.preventDefault();void guarded(()=>control('previous',p=>p.previousTrack()));}
});
window.addEventListener('online',()=>void guarded(reconnect));
document.addEventListener('visibilitychange',()=>{
  if(document.hidden) { hiddenAt=Date.now(); restartProgress(); }
  else {
    restartProgress();
    if(hiddenAt && Date.now()-hiddenAt>300000) void guarded(reconnect);
  }
});
requestAnimationFrame(()=>{log('first_paint',`${Math.round(performance.now())} ms frontend; timeOrigin ${performance.timeOrigin}`);});
if (!isTauri()) {
  status.textContent = 'Layout preview · open the Windows app to connect';
  document.querySelectorAll<HTMLButtonElement>('button:not(#clear)').forEach(button => { button.disabled = true; });
  element<HTMLInputElement>('seek').disabled = true;
  element<HTMLInputElement>('volume').disabled = true;
} else void guarded(async()=>{
  const saved=await invoke<boolean>('auth_status');status.textContent=saved?'Saved login found; connecting…':'Ready to sign in';
  if(saved)await connect();
});

import { createSignal, onMount, onCleanup, Show, For } from "solid-js";
import { listen } from "@tauri-apps/api/event";
import { isTauri } from "@tauri-apps/api/core";
import * as S from "./state";
import * as player from "./player/sdk";
import { openCard } from "./library";
import { beginRadio } from "./radio-start";
type Seed = { kind: string; id: string; artist: string; title: string | null; artist_id: string };
type Status = { state: string; session: number | null; seed: Seed | null; adventurousness: number; avoid_recent: boolean; allow_seed_artist: boolean; prefer_liked: boolean; match_sound: boolean; message: string | null; metrics: Record<string, unknown>; restored?: boolean };
export const [radioStatus, writeRadioStatus] = createSignal<Status>({state:"idle",session:null,seed:null,adventurousness:0.5,avoid_recent:true,allow_seed_artist:true,prefer_liked:true,match_sound:true,message:null,metrics:{}});
let statusRevision = 0;
function setRadioStatus(status: Status) { statusRevision++; writeRadioStatus(status); }
export async function startRadio(kind: string, id: string) {
  S.navigate("radio");
  setRadioStatus({...radioStatus(), state:"checking", message:null});
  try {
    await beginRadio({check:()=>S.rpc("radio_available"), activate:player.activate, start:()=>S.rpc("radio_start", {kind,id})});
  } catch (error) {
    setRadioStatus({...radioStatus(), state:"error", message:S.errorMessage(error)});
    throw error;
  }
}
export function RadioView(props: { search: () => void }) {
  let unlisten: (()=>void) | undefined, alive=true;
  onMount(() => {void S.guarded(async()=> {if(isTauri()){unlisten=await listen<Status>("radio_status",e=>setRadioStatus(e.payload));if(!alive)unlisten();}const revision=statusRevision;const status=await S.rpc<Status>("radio_snapshot");if(alive && revision===statusRevision)setRadioStatus(status);});});
  onCleanup(()=>{alive=false;unlisten?.();});
  function preferences(a=radioStatus().adventurousness, avoid=radioStatus().avoid_recent, allow=radioStatus().allow_seed_artist, liked=radioStatus().prefer_liked, sound=radioStatus().match_sound) {
    const before=radioStatus();setRadioStatus({...before,adventurousness:a,avoid_recent:avoid,allow_seed_artist:allow,prefer_liked:liked,match_sound:sound});
    void S.rpc("radio_set_adventurousness",{value:a,avoidRecent:avoid,allowSeedArtist:allow,preferLiked:liked,matchSound:sound}).catch(e=>{setRadioStatus(before);S.showError(e);});
  }
  const current=()=>S.playbackMode().mode==="local"?S.queue().current?.track:S.observedTrack();
  return <section class="radio-view">
    <div class="radio-controls">
      <span class="eyebrow">Radio station</span>
      <h2>{radioStatus().seed?.title ?? radioStatus().seed?.artist ?? "Choose your starting point"}</h2>
      <Show when={radioStatus().seed?.title}><p>{radioStatus().seed?.artist}</p></Show>
      <div class="radio-actions">
        <button class="primary" disabled={!current() || !S.ready()} onClick={()=>void S.guarded(()=>startRadio("track",current()!.id))}>Radio from current track</button>
        <button class="ghost" disabled={!current()?.artist_id || !S.ready()} onClick={()=>void S.guarded(()=>startRadio("artist",current()!.artist_id))}>Radio from current artist</button>
        <button class="ghost" onClick={props.search}>Search for a seed</button>
        <button class="ghost" disabled={radioStatus().state==="idle"} onClick={()=>void S.guarded(async()=>{await S.rpc("radio_stop");setRadioStatus(await S.rpc<Status>("radio_snapshot"));})}>Stop radio</button>
      </div>
      <Show when={radioStatus().state!=="idle" && S.playbackMode().mode==="local" && S.queue().current?.radio_session_id!=null && S.queue().current?.radio_session_id===radioStatus().session}>
        <div class="radio-actions" aria-label="Steer this station">
          <button onClick={()=>void S.guarded(async()=>{await S.rpc("radio_steer",{action:"more"});S.setQueueNotice("Steering toward this song");})}>More like this</button>
          <button onClick={()=>void S.guarded(async()=>{const artist=S.queue().current?.track.artists.split(", ")[0];await S.rpc("radio_steer",{action:"ban"});S.setQueueNotice(`No more ${artist} on this station`);})}>Not this artist</button>
        </div>
      </Show>
      <label class="radio-slider">Familiar <input aria-label="Radio adventurousness" type="range" min="0" max="1" step="0.25" value={radioStatus().adventurousness} onInput={e=>preferences(Number(e.currentTarget.value))}/> Adventurous</label>
      <div class="radio-toggles">
        <label><input type="checkbox" checked={radioStatus().avoid_recent} onChange={e=>preferences(undefined,e.currentTarget.checked)}/> Avoid recently played</label>
        <label><input type="checkbox" checked={radioStatus().allow_seed_artist} onChange={e=>preferences(undefined,undefined,e.currentTarget.checked)}/> Allow seed artist</label>
        <label><input type="checkbox" checked={radioStatus().prefer_liked} onChange={e=>preferences(undefined,undefined,undefined,e.currentTarget.checked)}/> Favor liked songs</label>
        <label><input type="checkbox" checked={radioStatus().match_sound} onChange={e=>preferences(undefined,undefined,undefined,undefined,e.currentTarget.checked)}/> Stay close to the seed's sound</label>
      </div>
      <p class="muted">Preferences apply to the next refill. Stop keeps the current track and queued songs.</p>
      <p class="radio-state" role="status" aria-live="polite">{radioStatus().state==="checking"?"Checking Radio availability…":radioStatus().state==="building"?"Building your next songs…":radioStatus().state==="ready"?(radioStatus().restored?"Resumed from your last session":"Radio ready"):radioStatus().state==="error"?radioStatus().message:"Pick a track or artist, or use Ctrl+Enter in search."}</p>
      <Show when={radioStatus().state==="error" && radioStatus().seed}>
        <div class="radio-actions"><button onClick={()=>void S.guarded(()=>startRadio(radioStatus().seed!.kind,radioStatus().seed!.id))}>Try this seed again</button>
        <button onClick={()=>openCard({kind:"artist",id:radioStatus().seed!.artist_id,name:radioStatus().seed!.artist})}>Browse artist albums</button></div>
      </Show>
    </div>
    <div class="section-title"><h3>Upcoming</h3><button class="ghost" onClick={()=>S.navigate("queue")}>Edit queue</button></div>
    <div class="track-scroll radio-upcoming" role="list" aria-label="Radio upcoming tracks">
      <Show when={S.playbackMode().mode==="local" && S.queue().source==="radio" && S.queue().radio_session_id===radioStatus().session} fallback={<p class="muted">Start a station to choose what comes next.</p>}>
        <For each={S.queue().upcoming.slice(0,30)}>{e=><div class="collection-row" role="listitem"><div class="track-name"><strong>{e.track.name}</strong><span>{e.track.artists}</span></div><span>{S.formatTime(e.track.duration_ms)}</span></div>}</For>
      </Show>
    </div>
  </section>;
}

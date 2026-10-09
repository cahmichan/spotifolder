import { createSignal, onCleanup } from "solid-js";
import * as S from "./state";
export async function addToQueue(id: string, name: string) {
  await S.rpc("play_cached_tracks", {ids:[id],mode:"enqueue"});
  S.setQueueNotice(`Added ${name} to queue`);
}
export function AddQueueButton(props: {track:{id:string;name:string}}) {
  const [pending,setPending]=createSignal(false);
  const [added,setAdded]=createSignal(false);
  let timer: ReturnType<typeof setTimeout> | undefined;
  onCleanup(()=>clearTimeout(timer));
  async function add() {
    if(pending()) return;
    setPending(true);
    try {
      await addToQueue(props.track.id,props.track.name);
      setAdded(true);
      clearTimeout(timer);
      timer=setTimeout(()=>setAdded(false),2000);
    } catch(error) { S.showError(error); }
    finally {setPending(false);}
  }
  return <button class="add-queue" aria-label={`Add ${props.track.name} to queue`} title="Add to queue" disabled={pending()} onDblClick={e=>e.stopPropagation()} onClick={e=>{e.stopPropagation();void add();}}>{pending()?"Adding…":added()?"Added ✓":"Add to queue"}</button>;
}

import { createSignal, onMount, Show } from "solid-js";
import * as S from "./state";
type Preferences = {media_keys:boolean; start_with_windows:boolean; notice:string|null};
export function WindowsSettings() {
  const [prefs, setPrefs] = createSignal<Preferences>({media_keys:false,start_with_windows:false,notice:null});
  const [loading, setLoading] = createSignal(true);
  onMount(() => { void S.guarded(async () => {
    try { setPrefs(await S.rpc<Preferences>("windows_preferences")); }
    finally { setLoading(false); }
  }); });
  async function change(key:string, enabled:boolean) {
    setLoading(true);
    try { setPrefs(await S.rpc<Preferences>("windows_preference",{key,enabled})); }
    catch(e) { S.showError(e); }
    finally { setLoading(false); }
  }
  return <div class="windows-settings">
    <h3>Windows</h3>
    <label><input type="checkbox" checked={prefs().media_keys} disabled={loading()} onChange={e=>void change("media_keys",e.currentTarget.checked)}/> Use media keys for Spotifolder</label>
    <p class="muted">Play/pause, next and previous work while another window is focused. Turn this off to let other apps use those keys.</p>
    <label><input type="checkbox" checked={prefs().start_with_windows} disabled={loading()} onChange={e=>void change("start_with_windows",e.currentTarget.checked)}/> Start with Windows</label>
    <p class="muted">Opens Spotifolder when you sign in to Windows. Music does not start automatically.</p>
    <Show when={prefs().notice}><p role="alert">{prefs().notice}</p></Show>
  </div>;
}

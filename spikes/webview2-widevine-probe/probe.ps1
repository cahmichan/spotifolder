$ErrorActionPreference = 'Stop'
$dir = Split-Path -Parent $MyInvocation.MyCommand.Path
Add-Type -AssemblyName System.Windows.Forms
Add-Type -Path (Join-Path $dir 'Microsoft.Web.WebView2.Core.dll')
Add-Type -Path (Join-Path $dir 'Microsoft.Web.WebView2.WinForms.dll')

$html = @'
<!doctype html><html><body><script>
const out = {};
const cfgAudio = (rob) => [{
  initDataTypes: ['cenc'],
  audioCapabilities: [{ contentType: 'audio/mp4; codecs="mp4a.40.2"', robustness: rob }],
}];
async function tryKS(ks, rob) {
  try {
    const a = await navigator.requestMediaKeySystemAccess(ks, cfgAudio(rob));
    return { ok: true, robustness: rob, cfg: a.getConfiguration().audioCapabilities };
  } catch (e) { return { ok: false, robustness: rob, err: String(e) }; }
}
function pssh() {
  // Widevine PSSH v0 with a single dummy key_id (protobuf field 2)
  const sys = [0xed,0xef,0x8b,0xa9,0x79,0xd6,0x4a,0xce,0xa3,0xc8,0x27,0xdc,0xd5,0x1d,0x21,0xed];
  const data = [0x12,0x10, ...Array(16).fill(0).map((_, i) => i + 1)];
  const size = 4 + 4 + 4 + 16 + 4 + data.length;
  return new Uint8Array([0,0,0,size, 0x70,0x73,0x73,0x68, 0,0,0,0, ...sys, 0,0,0,data.length, ...data]);
}
(async () => {
  out.secure = window.isSecureContext;
  out.userAgent = navigator.userAgent;
  out.widevine = [];
  for (const r of ['', 'SW_SECURE_CRYPTO', 'SW_SECURE_DECODE', 'HW_SECURE_ALL'])
    out.widevine.push(await tryKS('com.widevine.alpha', r));
  out.playready = await tryKS('com.microsoft.playready.recommendation', '');
  // Instantiate the CDM and generate a license challenge (no network, proves CDM loads)
  try {
    const a = await navigator.requestMediaKeySystemAccess('com.widevine.alpha', cfgAudio('SW_SECURE_CRYPTO'));
    const mk = await a.createMediaKeys();
    const s = mk.createSession('temporary');
    const msg = new Promise((res, rej) => {
      s.addEventListener('message', (ev) => res({ type: ev.messageType, bytes: ev.message.byteLength }));
      setTimeout(() => rej(new Error('no message event in 15s')), 15000);
    });
    await s.generateRequest('cenc', pssh());
    out.cdmChallenge = await msg;
  } catch (e) { out.cdmChallenge = { err: String(e) }; }
  window.chrome.webview.postMessage(JSON.stringify(out));
})();
</script></body></html>
'@

$form = New-Object System.Windows.Forms.Form
$form.Width = 400; $form.Height = 300
$form.ShowInTaskbar = $false
$form.WindowState = 'Minimized'
$wv = New-Object Microsoft.Web.WebView2.WinForms.WebView2
$wv.Dock = 'Fill'
$props = New-Object Microsoft.Web.WebView2.WinForms.CoreWebView2CreationProperties
$props.UserDataFolder = Join-Path $dir 'udf'
$wv.CreationProperties = $props
$form.Controls.Add($wv)

$script:result = 'TIMEOUT'
$timer = New-Object System.Windows.Forms.Timer
$timer.Interval = 45000
$timer.add_Tick({ $form.Close() })

$wv.add_CoreWebView2InitializationCompleted({
  param($s, $e)
  if (-not $e.IsSuccess) { $script:result = "INIT FAILED: $($e.InitializationException)"; $form.Close(); return }
  $wv.CoreWebView2.add_WebMessageReceived({ param($s2, $e2) $script:result = $e2.TryGetWebMessageAsString(); $form.Close() })
  $script:result = "RUNTIME " + $wv.CoreWebView2.Environment.BrowserVersionString
  $site = Join-Path $dir 'site'; New-Item -ItemType Directory -Force $site | Out-Null
  Set-Content -Path (Join-Path $site 'index.html') -Value $html -Encoding UTF8
  $wv.CoreWebView2.SetVirtualHostNameToFolderMapping('probe.localhost', $site, [Microsoft.Web.WebView2.Core.CoreWebView2HostResourceAccessKind]::Allow)
  $wv.CoreWebView2.Navigate('https://probe.localhost/index.html')
})
$form.add_Shown({ $timer.Start(); [void]$wv.EnsureCoreWebView2Async($null) })
[System.Windows.Forms.Application]::Run($form)
$wv.Dispose()
$script:result

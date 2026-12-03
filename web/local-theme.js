const query = new URLSearchParams(location.search);
const id = query.get('theme');
const child = document.querySelector('iframe');
const preview = query.has('preview');
const host = window.chrome?.webview;
let exportType = '';
function toChild(raw) {
    const message = typeof raw === 'string' ? JSON.parse(raw) : raw;
    if (message.t === 'snapshot' || message.t === 'record') exportType = message.t;
    child.contentWindow.postMessage(message, '*');
}
if (preview) {
    addEventListener('message', event => { if (event.source === parent) toChild(event.data); });
} else if (host) {
    host.addEventListener('message', event => toChild(event.data));
}
addEventListener('message', event => {
    if (event.source !== child.contentWindow || event.origin !== 'null') return;
    const data = event.data;
    if (data === 'ready') {
        if (preview) parent.postMessage(JSON.stringify({t:'ready'}),location.origin);
        else host?.postMessage('ready');
    } else if (!preview && exportType && typeof data === 'string') {
        if (data.startsWith(exportType+'|')) {exportType='';host?.postMessage(data);}
        else if (exportType==='record' && /^recprogress\|0(?:\.\d+)?$/.test(data)) host?.postMessage(data);
    }
});
if (/^local-[a-f0-9]{32}$/.test(id)) child.src=location.protocol+'//'+id+'.themes.local/?'+(preview?'preview=1':'wallpaper=1');

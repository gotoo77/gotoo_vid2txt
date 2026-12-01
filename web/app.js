'use strict';
const $ = id => document.getElementById(id);
let busy = false;
let pollTimer;
function controls(running) {
  busy = running;
  for (const id of ['url', 'mode', 'language', 'start']) $(id).disabled = running;
  $('progress').hidden = !running;
}
function showStatus(message, error = false) {
  $('status').textContent = message;
  $('status').classList.toggle('error', error);
}
function result(text = '', metrics = '') {
  $('result').value = text;
  $('metrics').textContent = metrics;
  $('copy').disabled = $('save').disabled = !text;
}
async function refresh() {
  clearTimeout(pollTimer);
  try {
    const response = await fetch('/api/status', {cache: 'no-store'});
    if (!response.ok) throw new Error('Serveur inaccessible');
    const s = await response.json();
    controls(s.state === 'running');
    if (s.state === 'running') {
      result();
      showStatus('Traitement en cours (acquisition, audio, transcription ou export)…');
      pollTimer = setTimeout(refresh, 800);
    } else if (s.state === 'done') {
      result(s.text, `${(s.elapsed_ms / 1000).toFixed(1)} s · ${s.text.length} caractères`);
      showStatus('Transcription terminée.');
    } else if (s.state === 'failed') {
      result();
      showStatus(s.message, true);
    } else {
      showStatus('Prêt.');
    }
  } catch {
    controls(busy);
    showStatus('Connexion au serveur interrompue. Nouvelle tentative…', true);
    pollTimer = setTimeout(refresh, 2000);
  }
}
$('form').addEventListener('submit', async event => {
  event.preventDefault();
  if (busy) return;
  const request = {url: $('url').value, mode: $('mode').value, language: $('language').value};
  controls(true);
  $('feedback').textContent = '';
  try {
    const response = await fetch('/api/transcribe', {method: 'POST', headers: {'Content-Type': 'application/json'}, body: JSON.stringify(request)});
    if (response.status === 409) { await refresh(); return; }
    if (!response.ok) {
      controls(false);
      showStatus(await response.text(), true);
      return;
    }
    result();
    await refresh();
  } catch {
    // The request may have been accepted before the connection failed.
    await refresh();
  }
});
$('copy').addEventListener('click', async () => {
  try {
    await navigator.clipboard.writeText($('result').value);
    $('feedback').textContent = 'Texte copié.';
  } catch {
    $('result').focus();
    $('result').select();
    $('feedback').textContent = 'Copie automatique indisponible : Ctrl+C pour copier la sélection.';
  }
});
$('save').addEventListener('click', () => {
  const url = URL.createObjectURL(new Blob([$('result').value], {type: 'text/plain;charset=utf-8'}));
  const link = document.createElement('a');
  link.href = url;
  link.download = 'transcription.txt';
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
});
controls(true);
refresh();

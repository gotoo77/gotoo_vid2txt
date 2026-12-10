'use strict';
const $ = id => document.getElementById(id);
const labels = {
  preparation: 'Préparation',
  captions: 'Recherche des sous-titres',
  acquisition: 'Acquisition de la vidéo',
  normalization: 'Normalisation audio',
  whisper: 'Transcription Whisper',
  diarization: 'Diarisation Nemotron et fusion',
  export: 'Export de la transcription',
  cache: 'Lecture du cache local'
};
let busy = false;
let pollTimer;
let epoch = 0;
let jobId = 0;
let diarizationAvailable = false;
let resultFormat = 'txt';
function isDialogue(value) { return value === 'simple' || value === 'adaptive'; }
function controls(running) {
  busy = running;
  for (const id of ['url', 'mode', 'language', 'start', 'refresh', 'diarization']) $(id).disabled = running;
  updateMode();
}
// Navigation only. The server remains authoritative for acquisition validation.
function sourceUrl(raw) {
  if (/^https:\/\/www\.facebook\.com\/reel\/[0-9]{1,32}$/.test(raw) ||
      /^https:\/\/www\.instagram\.com\/reels\/[A-Za-z0-9_-]{11}\/$/.test(raw)) return raw;
  try {
    const u = new URL(raw.trim());
    if (u.protocol !== 'https:' || u.username || u.password || u.port) return null;
    let id;
    if (u.hostname === 'youtu.be') {
      id = u.pathname.slice(1);
    } else if (['youtube.com', 'www.youtube.com', 'm.youtube.com'].includes(u.hostname)) {
      if (u.pathname === '/watch') {
        const ids = u.searchParams.getAll('v');
        if (ids.length !== 1) return null;
        id = ids[0];
      } else if (u.pathname.startsWith('/shorts/')) {
        id = u.pathname.slice('/shorts/'.length);
      }
    }
    if (typeof id !== 'string' || !/^[A-Za-z0-9_-]{11}$/.test(id)) return null;
    return 'https://www.youtube.com/watch?v=' + id;
  } catch {
    return null;
  }
}
function openSource() {
  const url = sourceUrl($('url').value);
  if (url) window.open(url, '_blank', 'noopener,noreferrer');
}
function updateMode() {
  const url = $('url').value;
  $('open-source').disabled = sourceUrl(url) === null;
  const facebook = /^https:\/\/www\.facebook\.com\/reel\/[0-9]{1,32}$/.test(url);
  const instagram = /^https:\/\/www\.instagram\.com\/reels\/[A-Za-z0-9_-]{11}\/$/.test(url);
  const platform = facebook ? 'Facebook Reels' : instagram ? 'Instagram Reels' : null;
  const audioOnly = platform !== null;
  if (!diarizationAvailable) $('diarization').value = 'none';
  const diarizing = isDialogue($('diarization').value);
  $('diarization').disabled = busy || !diarizationAvailable;
  $('mode').disabled = busy || diarizing;
  $('refresh').disabled = busy || diarizing;
  if (diarizing) {
    $('mode').value = 'whisper';
    $('refresh').checked = false;
  }
  $('diarization-help').textContent = !diarizationAvailable
    ? 'Diarisation non configurée sur le serveur.'
    : diarizing
      ? 'Whisper et Nemotron seront exécutés. Dialogue Markdown, cache désactivé pour ce mode.'
      : 'Facultatif : attribuer les interventions à des locuteurs anonymes.';
  const captions = $('mode').querySelector('[value="youtube"]');
  captions.disabled = audioOnly || diarizing;
  captions.hidden = audioOnly || diarizing;
  $('mode').querySelector('[value="auto"]').textContent = audioOnly
    ? 'Automatique (audio / Whisper)'
    : 'Automatique (sous-titres sur YouTube)';
  if (audioOnly && $('mode').value === 'youtube') $('mode').value = 'whisper';
  $('mode-help').textContent = diarizing
    ? 'La diarisation utilise obligatoirement Whisper.'
    : audioOnly
    ? platform + ' : les deux modes utilisent l’audio avec Whisper.'
    : 'YouTube : les trois sources sont disponibles. Facebook et Instagram Reels : Whisper ou Auto (audio), sans sous-titres YouTube.';
}
$('url').addEventListener('input', updateMode);
$('open-source').addEventListener('click', openSource);
$('diarization').addEventListener('change', updateMode);
function showStatus(message, error = false) {
  $('status').textContent = message;
  $('status').classList.toggle('error', error);
}
function result(text = '', metrics = '', diarization = 'none') {
  resultFormat = isDialogue(diarization) ? 'md' : 'txt';
  $('result-title').textContent = resultFormat === 'md' ? 'Dialogue acoustique' : 'Transcription';
  $('save').textContent = 'Exporter .' + resultFormat;
  $('result').value = text;
  $('metrics').textContent = metrics;
  $('copy').disabled = $('save').disabled = !text;
}
function clock(ms) {
  const seconds = Math.floor(ms / 1000);
  return String(Math.floor(seconds / 60)).padStart(2, '0') + ':' + String(seconds % 60).padStart(2, '0');
}
function duration(ms) { return (ms / 1000).toFixed(1) + ' s'; }
function addStage(stage, status, time = '') {
  const li = document.createElement('li');
  li.className = 'stage-' + status;
  const icon = document.createElement('span');
  icon.className = 'stage-icon';
  icon.textContent = {done: '✓', active: '●', pending: '○', failed: '!', cancelled: '■'}[status];
  const name = document.createElement('span');
  name.textContent = labels[stage] || stage;
  const elapsed = document.createElement('span');
  elapsed.className = 'stage-time';
  elapsed.textContent = time;
  li.append(icon, name, elapsed);
  $('stages').append(li);
}
function renderMonitor(s) {
  const running = s.state === 'running';
  $('monitor').hidden = s.state === 'idle';
  $('connection').textContent = running ? (s.cancelling ? 'Annulation demandée' : 'Serveur joignable') :
    ({done: 'Terminé', failed: 'Échec', cancelled: 'Annulé'}[s.state] || '');
  $('elapsed').textContent = clock(s.elapsed_ms);
  $('backend').textContent = s.cache_state === 'hit' ? 'Aucune nouvelle inférence' : s.cuda ? 'CUDA confirmé' : 'Non confirmé';
  const cacheLabels = {
    checking: 'Vérification du cache…', hit: 'HIT · transcription réutilisée',
    miss: 'MISS · aucune transcription compatible', bypass: 'Retranscription demandée',
    invalid: 'Entrée illisible · recalcul', unavailable: 'Cache indisponible · calcul normal'
  };
  let cacheMessage = isDialogue(s.diarization)
    ? 'Cache désactivé pour la diarisation (provenance modèle non qualifiée)'
    : cacheLabels[s.cache_state] || '';
  if (s.cache_saved === true) cacheMessage += ' · résultat enregistré';
  if (s.cache_saved === false) cacheMessage += ' · résultat non enregistré';
  if (s.cache_state === 'hit') {
    cacheMessage += ' · calcul précédent : ' + duration(s.cache_original_ms);
    if (s.cache_created_unix !== null) cacheMessage += ' · ' + new Date(s.cache_created_unix * 1000).toLocaleString();
  }
  $('cache-status').textContent = s.state === 'idle' ? '' : cacheMessage;
  $('cancel').disabled = !running || s.cancelling;
  jobId = s.job_id;
  $('stages').replaceChildren();
  for (const item of s.history) addStage(item.stage, 'done', duration(item.duration_ms));
  if (s.state !== 'idle') {
    addStage(s.stage, running ? 'active' : s.state === 'done' ? 'done' : s.state, duration(s.stage_elapsed_ms));
  }
  if (running) {
    const planned = s.mode === 'youtube' || (s.stage === 'captions' && s.captions_possible)
      ? ['captions', 'export']
      : [...(s.captions_possible ? ['captions'] : []), 'acquisition', 'normalization', 'whisper', ...(isDialogue(s.diarization) ? ['diarization'] : []), 'export'];
    const seen = new Set([...s.history.map(item => item.stage), s.stage]);
    if (s.stage !== 'export') {
      for (const stage of planned) if (!seen.has(stage)) addStage(stage, 'pending', 'En attente');
    }
  }
  $('stage-progress').hidden = !running;
  $('progress-label').textContent = labels[s.stage] || 'Traitement';
  $('percent').textContent = s.percent === null ? '' : s.percent + ' %';
  if (s.percent === null) $('progress').removeAttribute('value');
  else { $('progress').max = 100; $('progress').value = s.percent; }
  const age = s.elapsed_ms - (s.last_activity_ms ?? 0);
  $('activity').textContent = s.last_activity_ms === null ? 'Aucun événement reçu depuis le démarrage.' :
    'Dernière progression observée : il y a ' + Math.floor(age / 1000) + ' s.';
  if (age >= 30000) $('activity').textContent += ' Pas de progression récente ; blocage non confirmé.';
  $('activity').classList.toggle('warning', age >= 30000);
  const logs = [cacheMessage, ...s.history.map(item => clock(item.at_ms) + ' · ' + labels[item.stage] + ' terminée')];
  if (s.state !== 'idle') logs.push(clock(s.elapsed_ms - s.stage_elapsed_ms) + ' · ' + labels[s.stage] + ' démarrée');
  if (s.cuda) logs.push('Backend CUDA détecté dans les diagnostics Whisper');
  if (s.percent !== null) logs.push(clock(s.last_activity_ms ?? 0) + ' · Whisper : ' + s.percent + ' %');
  if (!running && s.state !== 'idle') logs.push(clock(s.elapsed_ms) + ' · ' + ({done: 'Terminé', failed: 'Échec', cancelled: 'Annulé'}[s.state]));
  $('journal').textContent = logs.join('\n');
}
function invalidate() {
  clearTimeout(pollTimer);
  return ++epoch;
}
async function refresh(token = epoch) {
  clearTimeout(pollTimer);
  try {
    const response = await fetch('/api/status', {cache: 'no-store', signal: AbortSignal.timeout(5000)});
    if (!response.ok) throw new Error('Serveur inaccessible');
    const s = await response.json();
    if (token !== epoch) return;
    diarizationAvailable = s.diarization_available === true;
    renderMonitor(s);
    controls(s.state === 'running');
    if (s.state === 'running') {
      result();
      showStatus(s.cancelling ? 'Annulation en cours…' : 'Traitement en cours.');
      pollTimer = setTimeout(() => refresh(token), 600);
    } else if (s.state === 'done') {
      result(s.text, `${(s.elapsed_ms / 1000).toFixed(1)} s · ${s.text.length} caractères`, s.diarization);
      showStatus(s.cache_state === 'hit' ? 'Transcription existante retrouvée. Aucun nouveau calcul.' : isDialogue(s.diarization) ? 'Dialogue terminé.' : 'Transcription terminée.');
    } else if (s.state === 'failed') {
      result();
      showStatus(s.message + ' Étape : ' + (labels[s.stage] || s.stage), true);
    } else if (s.state === 'cancelled') {
      result();
      showStatus('Traitement annulé.');
    } else {
      showStatus('Prêt.');
    }
  } catch {
    if (token !== epoch) return;
    controls(true);
    $('cancel').disabled = true;
    $('connection').textContent = 'Connexion perdue';
    showStatus('Connexion au serveur interrompue ; état du traitement inconnu. Nouvelle tentative…', true);
    pollTimer = setTimeout(() => refresh(token), 2000);
  }
}
$('form').addEventListener('submit', async event => {
  event.preventDefault();
  if (busy) return;
  const token = invalidate();
  const request = {url: $('url').value, mode: $('mode').value, language: $('language').value, refresh: $('refresh').checked, diarization: $('diarization').value || 'none'};
  controls(true);
  $('feedback').textContent = '';
  $('cancel').disabled = true;
  showStatus('Démarrage…');
  try {
    const response = await fetch('/api/transcribe', {method: 'POST', headers: {'Content-Type': 'application/json'}, body: JSON.stringify(request), signal: AbortSignal.timeout(5000)});
    if (response.status === 409) { await refresh(token); return; }
    if (!response.ok) {
      controls(false);
      showStatus(await response.text(), true);
      return;
    }
    result();
    await refresh(token);
  } catch {
    await refresh(token);
  }
});
$('cancel').addEventListener('click', async () => {
  if (!busy || $('cancel').disabled) return;
  const token = invalidate();
  $('cancel').disabled = true;
  showStatus('Demande d’annulation…');
  try {
    await fetch('/api/cancel', {method: 'POST', headers: {'Content-Type': 'application/json'}, body: JSON.stringify({job_id: jobId}), signal: AbortSignal.timeout(5000)});
  } catch {
    // The server may have received the cancellation before the connection failed.
  }
  await refresh(token);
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
  const url = URL.createObjectURL(new Blob([$('result').value], {type: resultFormat === 'md' ? 'text/markdown;charset=utf-8' : 'text/plain;charset=utf-8'}));
  const link = document.createElement('a');
  link.href = url;
  link.download = resultFormat === 'md' ? 'dialogue.md' : 'transcription.txt';
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
});
controls(true);
refresh();

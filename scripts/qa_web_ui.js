#!/usr/bin/env node
'use strict';
// Execute the shipped JS with a minimal DOM seam; no browser/network dependency.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const web = path.join(__dirname, '..', 'web');
const elements = new Map();
function element() {
  return {
    value: '', disabled: false, textContent: '', hidden: false, handlers: {}, children: [],
    classList: {toggle() {}}, addEventListener(type, handler) { this.handlers[type] = handler; },
    append(...children) { this.children.push(...children); },
    replaceChildren() { this.children = []; }, removeAttribute() {},
  };
}
const html = fs.readFileSync(path.join(web, 'index.html'), 'utf8');
for (const [, id] of html.matchAll(/\bid="([^"]+)"/g)) elements.set(id, element());
const $ = id => {
  assert(elements.has(id), 'Missing HTML element: ' + id);
  return elements.get(id);
};
const mode = $('mode');
mode.options = [...html.match(/<select id="mode"[^>]*>([\s\S]*?)<\/select>/)[1]
  .matchAll(/<option value="([^"]+)">/g)].map(([, value]) => ({value, disabled: false}));
mode.querySelector = selector => mode.options.find(option => selector === '[value="' + option.value + '"]');
mode.value = 'whisper';
const opened = [];
const context = vm.createContext({
  window: {open: (...args) => opened.push(args)},
  document: {getElementById: $, createElement: element},
  URL, Blob, AbortSignal, Date, Set,
  fetch: () => new Promise(() => {}), setTimeout, clearTimeout,
});
vm.runInContext(fs.readFileSync(path.join(web, 'app.js'), 'utf8'), context);
function input(url) {
  $('url').value = url;
  assert.equal(typeof $('url').handlers.input, 'function', 'URL changes must update mode availability');
  $('url').handlers.input();
}
vm.runInContext('controls(false)', context);
input('https://www.youtube.com/watch?v=7Yx_7byZiFU');
assert(mode.options.every(option => !option.disabled));
mode.value = 'youtube';
input('https://www.facebook.com/reel/2293031198220525');
assert.equal(mode.value, 'whisper');
assert.equal(mode.querySelector('[value="youtube"]').disabled, true);
assert.match($('mode-help').textContent, /Facebook/);
assert.equal(mode.querySelector('[value="youtube"]').hidden, true);
assert.equal(mode.querySelector('[value="auto"]').textContent,
  'Automatique (audio / Whisper)');
mode.value = 'auto';
input('https://www.facebook.com/reel/1');
assert.equal(mode.value, 'auto');
vm.runInContext('controls(true); controls(false)', context);
assert.equal(mode.disabled, false);
assert.equal(mode.querySelector('[value="youtube"]').disabled, true);
input('https://youtu.be/7Yx_7byZiFU');
assert(mode.options.every(option => !option.disabled));
assert.equal(mode.querySelector('[value="youtube"]').hidden, false);
assert.equal(mode.querySelector('[value="auto"]').textContent,
  'Automatique (sous-titres sur YouTube)');
mode.value = 'youtube';
input('https://www.youtube.com/watch?v=7Yx_7byZiFU');
assert.equal(mode.value, 'youtube');
// Instagram mode availability and platform transitions.
mode.value = 'youtube';
input('https://www.instagram.com/reels/DgKb8ORul0B/');
assert.equal(mode.value, 'whisper');
assert.equal(mode.querySelector('[value="youtube"]').disabled, true);
assert.equal(mode.querySelector('[value="youtube"]').hidden, true);
assert.match($('mode-help').textContent, /Instagram/);
assert.equal(mode.querySelector('[value="auto"]').textContent,
  'Automatique (audio / Whisper)');

mode.value = 'auto';
input('https://www.instagram.com/reels/DaxwLfnMZEU/');
assert.equal(mode.value, 'auto');
vm.runInContext('controls(true); controls(false)', context);
assert.equal(mode.disabled, false);
assert.equal(mode.querySelector('[value="youtube"]').hidden, true);

input('https://www.facebook.com/reel/1');
assert.equal(mode.value, 'auto');
assert.match($('mode-help').textContent, /Facebook/);

input('https://youtu.be/7Yx_7byZiFU');
assert.equal(mode.querySelector('[value="youtube"]').disabled, false);
assert.equal(mode.querySelector('[value="youtube"]').hidden, false);
assert.equal(mode.querySelector('[value="auto"]').textContent,
  'Automatique (sous-titres sur YouTube)');

// Render the execution stages from server capability, not the current form URL.
context.snapshot = {
  state: 'running', mode: 'auto', captions_possible: false, stage: 'preparation',
  job_id: 1, elapsed_ms: 0, stage_elapsed_ms: 0, last_activity_ms: null,
  history: [], percent: null, cuda: false, cancelling: false, cache_state: 'miss',
};
vm.runInContext('renderMonitor(snapshot)', context);
assert.deepEqual($('stages').children.map(li => li.children[1].textContent),
  ['Préparation', 'Acquisition de la vidéo', 'Normalisation audio', 'Transcription Whisper', 'Export de la transcription']);
context.snapshot.captions_possible = true;
vm.runInContext('renderMonitor(snapshot)', context);
assert($('stages').children.some(li => li.children[1].textContent === 'Recherche des sous-titres'));
console.log('Web UI mode availability (shipped JS, DOM seam): PASS');
// Configuration and output type must come from the server, not from stale form state.
assert.equal($('diarization').disabled, true);
vm.runInContext('diarizationAvailable = true; controls(false)', context);
assert.equal($('diarization').disabled, false);
mode.value = 'youtube';
$('diarization').value = 'adaptive';
$('refresh').checked = true;
$('diarization').handlers.change();
assert.equal(mode.value, 'whisper');
assert.equal(mode.disabled, true);
assert.equal($('refresh').disabled, true);
assert.equal($('refresh').checked, false);
context.snapshot.diarization = 'adaptive';
context.snapshot.mode = 'whisper';
context.snapshot.captions_possible = false;
context.snapshot.cache_state = 'unavailable';
vm.runInContext('renderMonitor(snapshot)', context);
assert.deepEqual($('stages').children.map(li => li.children[1].textContent),
  ['Préparation', 'Acquisition de la vidéo', 'Normalisation audio', 'Transcription Whisper', 'Diarisation Nemotron et fusion', 'Export de la transcription']);
assert.match($('cache-status').textContent, /Cache désactivé/);
$('diarization').value = 'none';
$('diarization').handlers.change();
assert.equal(mode.disabled, false);
assert.equal($('refresh').disabled, false);
vm.runInContext("result('dialogue', '', 'adaptive')", context);
assert.equal($('save').textContent, 'Exporter .md');
assert.equal($('result-title').textContent, 'Dialogue acoustique');
assert.equal(vm.runInContext('resultFormat', context), 'md');
vm.runInContext("result('transcription')", context);
assert.equal($('save').textContent, 'Exporter .txt');
assert.equal(vm.runInContext('resultFormat', context), 'txt');
vm.runInContext('diarizationAvailable = false; controls(false)', context);
assert.equal($('diarization').disabled, true);
console.log('DIAR-P054A UI (shipped JS, DOM seam): PASS');


// Open source: local navigation only, also usable while a job is running.
const sourceButton = $('open-source');
assert.equal(typeof sourceButton.handlers.click, 'function');
assert.match(html, /<button[^>]*id="open-source"[^>]*type="button"/);
for (const [raw, expected] of [
  ['https://youtu.be/7Yx_7byZiFU?si=discard', 'https://www.youtube.com/watch?v=7Yx_7byZiFU'],
  ['https://m.youtube.com/watch?v=7Yx_7byZiFU', 'https://www.youtube.com/watch?v=7Yx_7byZiFU'],
  ['https://www.youtube.com/shorts/7Yx_7byZiFU', 'https://www.youtube.com/watch?v=7Yx_7byZiFU'],
  ['https://www.facebook.com/reel/2293031198220525', 'https://www.facebook.com/reel/2293031198220525'],
  ['https://www.instagram.com/reels/DgKb8ORul0B/', 'https://www.instagram.com/reels/DgKb8ORul0B/'],
]) {
  input(raw);
  assert.equal(sourceButton.disabled, false);
  sourceButton.handlers.click();
  assert.deepEqual(opened.pop(), [expected, '_blank', 'noopener,noreferrer']);
}
for (const raw of ['', 'not a URL', 'javascript:alert(1)', 'file:///etc/passwd',
  'http://youtu.be/7Yx_7byZiFU', 'https://youtu.be.evil.test/7Yx_7byZiFU',
  'https://evil.test/?v=7Yx_7byZiFU', 'https://user@youtu.be/7Yx_7byZiFU',
  'https://www.youtube.com/watch?v=7Yx_7byZiFU&v=7Yx_7byZiFU',
  'https://www.facebook.com/reel/1?x=1', 'https://www.instagram.com/reels/DgKb8ORul0B']) {
  input(raw);
  assert.equal(sourceButton.disabled, true, raw);
  sourceButton.handlers.click();
  assert.equal(opened.length, 0, raw);
}
input('https://youtu.be/7Yx_7byZiFU');
vm.runInContext('controls(true)', context);
assert.equal($('url').disabled, true);
assert.equal(sourceButton.disabled, false);
sourceButton.handlers.click();
assert.deepEqual(opened.pop(), ['https://www.youtube.com/watch?v=7Yx_7byZiFU', '_blank', 'noopener,noreferrer']);
vm.runInContext('controls(false)', context);
console.log('DIAR-P054A open source (DOM seam): PASS');

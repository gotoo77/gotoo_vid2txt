'use strict';
function metadata(item) {
  return (item.metadata || []).find(m => m.name === 'gpe.cli-ui')?.value || {};
}
function fields(command) {
  return [
    ...(command.arguments || []).map(a => ({key: a.name, positional: true, arg: a, item: a})),
    ...(command.options || []).map(o => {
      const args = o.arguments || [];
      if (args.length > 1) throw Error('Unsupported option: ' + o.name);
      return {key: o.name, positional: false, arg: args[0], item: o};
    })
  ].map(f => {
    const m = metadata(f.item);
    const a = f.arg;
    if (a && (a.arity?.minimum !== 1 || a.arity?.maximum !== 1)) throw Error('Unsupported arity: ' + f.key);
    if (!m.group || !['primary', 'advanced', 'local'].includes(m.group)) throw Error('Missing exposure policy: ' + f.key);
    return {...f, group: m.group, defaults: m.defaults || [], required: !!f.item.required,
      choices: a?.acceptedValues || [], kind: !a ? 'boolean' : a.acceptedValues?.length ? 'select' : 'text'};
  });
}
function compose(root, command, values) {
  const options = [], positional = [], issues = [];
  for (const f of fields(command)) {
    const v = values[f.key];
    if (f.kind === 'boolean') {
      if (v === true) options.push(f.key);
      else if (f.required) issues.push('Requis : ' + f.key);
      continue;
    }
    if (v === undefined || v === '') {
      if (f.required && !f.defaults.length) issues.push('Requis : ' + f.key);
      continue;
    }
    if (typeof v !== 'string' || v.includes('\0') || /[\r\n]/.test(v)) {
      issues.push('Valeur invalide : ' + f.key); continue;
    }
    if (f.choices.length && !f.choices.includes(v)) { issues.push('Choix invalide : ' + f.key); continue; }
    if (f.positional) positional.push(v);
    else options.push(f.key + '=' + v);
  }
  for (const r of metadata(command).rules || []) {
    const field = fields(command).find(f => f.key === r.when.field);
    const effective = values[r.when.field] || field?.defaults[0];
    if (effective === r.when.equals && r.forbid.some(k => values[k] !== undefined && values[k] !== '' && values[k] !== false)) issues.push(r.message);
  }
  return {argv: [root.name, command.name, ...options, ...(positional.length ? ['--', ...positional] : [])], issues};
}
function shellQuote(s) {
  return /^[a-zA-Z0-9_./:=+-]+$/.test(s) ? s : "'" + s.replaceAll("'", "'\"'\"'") + "'";
}
if (typeof module !== 'undefined') module.exports = {fields, compose, shellQuote};
if (typeof document !== 'undefined') {
  const $ = id => document.getElementById(id);
  const el = (tag, text, cls) => {const e = document.createElement(tag); if (text !== undefined) e.textContent = text; if (cls) e.className = cls; return e;};
  let schema, command, values = {};
  function update() {
    const result = compose(schema.command, command, values);
    $('argv').textContent = JSON.stringify(result.argv, null, 2);
    $('shell').textContent = result.argv.map(shellQuote).join(' ');
    $('issues').textContent = result.issues.length ? result.issues.join('\n') : 'Forme compatible avec le contrat partiel. Validation finale par la CLI.';
    $('issues').className = result.issues.length ? 'warning' : 'good';
    $('copy').disabled = !!result.issues.length;
  }
  function render() {
    command = schema.command.commands.find(c => c.name === $('command').value);
    values = {};
    $('description').textContent = command.description || '';
    const fs = fields(command);
    $('count').textContent = fs.length + ' paramètres reflétés';
    for (const group of ['primary', 'advanced', 'local']) {
      const section = $(group);
      section.replaceChildren();
      for (const f of fs.filter(f => f.group === group)) {
        const card = el('div', undefined, 'field');
        const label = el('label', f.key + (f.required ? ' *' : ''));
        const control = el(f.kind === 'select' ? 'select' : 'input');
        control.id = 'field-' + f.key;
        label.htmlFor = control.id;
        if (f.kind === 'boolean') {
          control.type = 'checkbox';
        } else if (f.kind === 'select') {
          const omitted = el('option', f.defaults.length ? 'Par défaut : ' + f.defaults.join(', ') : 'Non spécifié (configuration)');
          omitted.value = ''; control.append(omitted);
          for (const v of f.choices) { const opt = el('option', v); opt.value = v; control.append(opt); }
        } else {
          control.type = 'text';
          control.placeholder = f.defaults.join(', ') || (f.required ? 'Valeur requise' : 'Non spécifié');
        }
        control.addEventListener('input', () => {values[f.key] = f.kind === 'boolean' ? control.checked : control.value; update();});
        card.append(label, control, el('small', f.item.description || ''));
        if (f.item.aliases?.length) card.append(el('small', 'Alias : ' + f.item.aliases.join(', ')));
        section.append(card);
      }
    }
    update();
  }
  function load(value) {
    if (value.opencli !== '0.1.0' || !Array.isArray(value.command?.commands) || !value.command.commands.length) throw Error('Contrat OpenCLI 0.1 attendu');
    for (const c of value.command.commands) fields(c);
    schema = value;
    $('tool').textContent = value.info.title + ' · ' + value.info.version;
    $('command').replaceChildren();
    for (const c of value.command.commands) {const opt = el('option', c.name); opt.value = c.name; $('command').append(opt);}
    render();
  }
  $('command').addEventListener('change', render);
  $('copy').addEventListener('click', async () => {
    try { await navigator.clipboard.writeText($('shell').textContent); $('feedback').textContent = 'Commande copiée.'; }
    catch { $('feedback').textContent = 'Copie indisponible : sélectionner la commande manuellement.'; }
  });
  $('load').addEventListener('change', async () => {
    try {const file = $('load').files[0]; if (!file || file.size > 1048576) throw Error('Fichier absent ou trop volumineux'); load(JSON.parse(await file.text())); $('feedback').textContent = 'Contrat chargé.';}
    catch (e) {$('feedback').textContent = e.message;}
  });
  try { load(JSON.parse($('contract').textContent)); }
  catch (e) { $('feedback').textContent = e.message; }
}

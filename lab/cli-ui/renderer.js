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
// Presentation is an optional projection. It never feeds compose().
function validatePresentation(schema, candidate) {
  function object(value, keys, label) {
    if (!value || typeof value !== 'object' || Array.isArray(value)) throw Error(label + ' : objet attendu');
    for (const key of Object.keys(value)) if (!keys.includes(key)) throw Error(label + ' : propriété inconnue ' + key);
  }
  function string(value, label) {
    if (typeof value !== 'string' || value.length > 500) throw Error(label + ' : texte invalide');
  }
  const known = new Map();
  for (const command of schema.command.commands) for (const f of fields(command)) {
    if (!known.has(f.key)) known.set(f.key, []);
    known.get(f.key).push(f);
  }
  object(candidate, ['version','title','subtitle','theme','layout','groups','fields'], 'Présentation');
  if (candidate.version !== 1) throw Error('Version de présentation inconnue');
  for (const key of ['title','subtitle']) if (Object.hasOwn(candidate,key)) string(candidate[key], key);
  if (Object.hasOwn(candidate,'layout') && !['two-columns','single-column'].includes(candidate.layout)) throw Error('Disposition inconnue');
  if (Object.hasOwn(candidate,'theme')) {
    object(candidate.theme, ['accent','background','panel'], 'Thème');
    for (const color of Object.values(candidate.theme)) if (typeof color !== 'string' || !/^#[0-9a-f]{6}$/i.test(color)) throw Error('Couleur hexadécimale #RRGGBB attendue');
  }
  const assigned = new Set();
  if (Object.hasOwn(candidate,'groups')) {
    if (!Array.isArray(candidate.groups) || candidate.groups.length > 64) throw Error('Groupes invalides');
    for (const g of candidate.groups) {
      object(g,['label','fields','collapsed'],'Groupe');
      string(g.label,'Libellé du groupe');
      if (typeof g.collapsed !== 'boolean' || !Array.isArray(g.fields)) throw Error('Groupe invalide');
      const visibility = new Set();
      for (const key of g.fields) {
        if (!known.has(key) || assigned.has(key)) throw Error('Champ inconnu ou dupliqué : ' + key);
        assigned.add(key);
        for (const f of known.get(key)) visibility.add(f.group === 'local');
      }
      if (visibility.size > 1) throw Error('Ne pas mélanger configuration locale et paramètres utilisateur');
    }
  }
  if (Object.hasOwn(candidate,'fields')) {
    const overrides = candidate.fields;
    if (!overrides || typeof overrides !== 'object' || Array.isArray(overrides)) throw Error('Champs de présentation invalides');
    for (const [key, config] of Object.entries(overrides)) {
      if (!known.has(key)) throw Error('Champ inconnu : ' + key);
      object(config,['label','help','placeholder','widget','suggestions','choicesLabels'],key);
      for (const name of ['label','help','placeholder']) if (Object.hasOwn(config,name)) string(config[name],key);
      for (const f of known.get(key)) {
        const widgets = {boolean:['checkbox'],select:['select','radio'],text:['text','suggestions']}[f.kind];
        if (Object.hasOwn(config,'widget') && !widgets.includes(config.widget)) throw Error('Widget incompatible : ' + key);
        if (Object.hasOwn(config,'suggestions')) {
          if (f.kind !== 'text' || !Array.isArray(config.suggestions) || config.suggestions.length > 100) throw Error('Suggestions incompatibles : ' + key);
          for (const value of config.suggestions) string(value,key);
        }
        if (Object.hasOwn(config,'choicesLabels')) {
          if (f.kind !== 'select') throw Error('Libellés de choix incompatibles : ' + key);
          object(config.choicesLabels,f.choices,key);
          for (const value of Object.values(config.choicesLabels)) string(value,key);
        }
      }
    }
  }
  return structuredClone(candidate);
}
function presentationPlan(command, presentation = null) {
  const fs = fields(command);
  const remaining = new Map(fs.map(f => [f.key,f]));
  const groups = [];
  function take(label, keys, collapsed) {
    const items = [];
    for (const key of keys) {
      const field = remaining.get(key);
      if (!field) continue;
      remaining.delete(key);
      const config = presentation && Object.hasOwn(presentation.fields || {},key) ? presentation.fields[key] : {};
      items.push({field,config});
    }
    if (items.length) groups.push({label,collapsed,items});
  }
  for (const g of presentation?.groups || []) take(g.label,g.fields,g.collapsed);
  for (const [key,label,collapsed] of [['primary','Paramètres principaux',false],['advanced','Options avancées',true],['local','Configuration locale et chemins',true]]) {
    take(label,fs.filter(f=>f.group===key).map(f=>f.key),collapsed);
  }
  return groups;
}
if (typeof module !== 'undefined') module.exports = {fields, compose, shellQuote, validatePresentation, presentationPlan};
if (typeof document !== 'undefined') {
  const $ = id => document.getElementById(id);
  const el = (tag, text, cls) => {const e = document.createElement(tag); if (text !== undefined) e.textContent = text; if (cls) e.className = cls; return e;};
  let schema, command, presentation = null, initialPresentation = null, mode = 'zero';
  let byCommand = new Map();
  function values() { return byCommand.get(command.name); }
  function update() {
    const result = compose(schema.command, command, values());
    $('argv').textContent = JSON.stringify(result.argv, null, 2);
    $('shell').textContent = result.argv.map(shellQuote).join(' ');
    $('issues').textContent = result.issues.length ? result.issues.join('\n') : 'Forme compatible avec le contrat partiel. Validation finale par la CLI.';
    $('issues').className = result.issues.length ? 'warning' : 'good';
    $('copy').disabled = !!result.issues.length;
  }
  function renderField({field:f,config:c}) {
    const wrap=el('div',undefined,'field');
    const label=el('label',(c.label || f.key)+(f.required?' *':''));
    const id='field-'+f.key;
    const widget=c.widget || (f.kind==='boolean'?'checkbox':f.kind);
    const current=values()[f.key];
    function set(value) { values()[f.key]=value; update(); }
    const omitted=f.defaults.length?'Par défaut : '+f.defaults.join(', '):'Non spécifié (configuration)';
    const display=v=>Object.hasOwn(c.choicesLabels || {},v)?c.choicesLabels[v]:v;
    if (widget==='radio') {
      const group=el('fieldset',undefined,'radio-group');
      group.append(el('legend',label.textContent));
      for (const v of ['',...f.choices]) {
        const item=el('label',undefined,'radio-option');
        const input=el('input'); input.type='radio';input.name=id;input.value=v;input.checked=(current||'')===v;
        input.addEventListener('change',()=>{if(input.checked)set(v)});
        item.append(input,el('span',v?display(v):omitted));group.append(item);
      }
      wrap.append(group);
    } else {
      const control=el(widget==='select'?'select':'input');control.id=id;label.htmlFor=id;
      if (widget==='checkbox') { control.type='checkbox';control.checked=current===true; }
      else if (widget==='select') {
        for (const v of ['',...f.choices]) { const option=el('option',v?display(v):omitted);option.value=v;control.append(option); }
        control.value=current||'';
      } else {
        control.type='text';control.value=current||'';
        control.placeholder=c.placeholder || f.defaults.join(', ') || (f.required?'Valeur requise':'Non spécifié');
        if (widget==='suggestions') {
          const list=el('datalist');list.id=id+'-suggestions';control.setAttribute('list',list.id);
          for(const v of c.suggestions||[]) {const option=el('option');option.value=v;list.append(option);}
          wrap.append(list);
        }
      }
      control.addEventListener('input',()=>set(widget==='checkbox'?control.checked:control.value));
      wrap.append(label,control);
    }
    wrap.append(el('small',c.help ?? f.item.description ?? ''));
    if(f.item.aliases?.length)wrap.append(el('small','Alias : '+f.item.aliases.join(', ')));
    return wrap;
  }
  function render() {
    command=schema.command.commands.find(c=>c.name===$('command').value);
    if (!byCommand.has(command.name)) byCommand.set(command.name,Object.create(null));
    const active=mode==='rich'?presentation:null;
    $('zero').setAttribute('aria-pressed',String(mode==='zero'));
    $('rich').setAttribute('aria-pressed',String(mode==='rich'));
    $('title').textContent=active?.title||'Le binaire décrit son interface.';
    $('subtitle').textContent=active?.subtitle||'Formulaire généré depuis le contrat CLI. Composition uniquement, aucune exécution.';
    $('layout').className='layout'+(active?.layout==='single-column'?' single':'');
    const theme={accent:'#4c91f8',background:'#101520',panel:'#192333',...active?.theme};
    for (const [key,value] of Object.entries(theme)) document.documentElement.style.setProperty('--'+key,value);
    $('description').textContent=command.description||'';
    $('count').textContent=fields(command).length+' paramètres reflétés';
    $('groups').replaceChildren();
    for(const g of presentationPlan(command,active)) {
      const section=el(g.collapsed?'details':'section',undefined,'field-group');
      section.append(el(g.collapsed?'summary':'h3',g.label));
      for(const field of g.items)section.append(renderField(field));
      $('groups').append(section);
    }
    update();
  }
  function load(value, profile = null) {
    if(value.opencli!=='0.1.0'||!Array.isArray(value.command?.commands)||!value.command.commands.length)throw Error('Contrat OpenCLI 0.1 attendu');
    for(const c of value.command.commands)fields(c);
    // Validate before replacing the current application state.
    const validated=profile===null?null:validatePresentation(value,profile);
    schema=value;presentation=validated;initialPresentation=validated;
    mode=presentation?'rich':'zero';byCommand=new Map();
    $('tool').textContent=value.info.title+' · '+value.info.version;
    $('command').replaceChildren();
    for(const c of value.command.commands){const option=el('option',c.name);option.value=c.name;$('command').append(option);}
    $('editor').value=JSON.stringify(presentation||{version:1},null,2);
    render();
  }
  $('command').addEventListener('change',render);
  $('zero').addEventListener('click',()=>{mode='zero';render()});
  $('rich').addEventListener('click',()=>{mode='rich';render()});
  $('apply').addEventListener('click',()=>{
    try {
      if($('editor').value.length>1048576)throw Error('Présentation trop volumineuse');
      const candidate=validatePresentation(schema,JSON.parse($('editor').value));
      presentation=candidate;mode='rich';render();$('presentation-status').textContent='Présentation appliquée. Arguments conservés.';
    } catch(e) {$('presentation-status').textContent=e.message;}
  });
  $('reset').addEventListener('click',()=>{
    presentation=initialPresentation;mode=presentation?'rich':'zero';
    $('editor').value=JSON.stringify(presentation||{version:1},null,2);
    render();$('presentation-status').textContent='Présentation réinitialisée.';
  });
  $('copy').addEventListener('click',async()=>{
    try{await navigator.clipboard.writeText($('shell').textContent);$('feedback').textContent='Commande copiée.'}
    catch{$('feedback').textContent='Copie indisponible : sélectionner la commande manuellement.'}
  });
  $('load').addEventListener('change',async()=>{
    try{const file=$('load').files[0];if(!file||file.size>1048576)throw Error('Fichier absent ou trop volumineux');load(JSON.parse(await file.text()));$('feedback').textContent='Contrat chargé, présentation réinitialisée.'}
    catch(e){$('feedback').textContent=e.message}
  });
  try {
    const actual=JSON.parse($('contract').textContent);
    try {load(actual,JSON.parse($('presentation').textContent))}
    catch(e){load(actual);$('presentation-status').textContent='Profil initial refusé : '+e.message;$('feedback').textContent='Présentation invalide. Mode Zero-config actif.';}
  } catch(e){$('feedback').textContent=e.message}
}

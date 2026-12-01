'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const {fields, compose, shellQuote, validatePresentation, presentationPlan} = require('./renderer.js');
const schema = JSON.parse(fs.readFileSync(process.argv[2], 'utf8'));
const root = schema.command;
const transcribe = root.commands.find(c => c.name === 'transcribe');
const doctor = root.commands.find(c => c.name === 'doctor');
assert.equal(fields(transcribe).length, 16);
assert.equal(fields(doctor).length, 10);
const f = fields(transcribe).find(f => f.key === '--exporter');
assert.deepEqual(f.choices, ['txt','json']);
assert.equal(fields(transcribe).find(f => f.key === '--force').kind, 'boolean');
assert.ok(compose(root, transcribe, {}).issues.length);
assert.ok(compose(root, transcribe, {input:'https://example.test/a','--transcript-source':'youtube','--audio-out':'a.wav'}).issues.length);
assert.ok(compose(root, transcribe, {input:'x','--exporter':'invalid'}).issues.length);
const result = compose(root, transcribe, {input:'https://example.test/media?a=1&b=2','--exporter':'json','--language':'en','--transcript-source':'whisper','--dry-run':true});
assert.deepEqual(result.issues, []);
assert.ok(result.argv.includes('--dry-run'));
assert.ok(!result.argv.some(a => a.startsWith('--model')));
assert.equal(shellQuote("a'b"), "'a'\"'\"'b'");
// Different command and a new option: no renderer modification required.
const meta = (group) => [{name:'gpe.cli-ui',value:{group}}];
const scalar = (name, choices=[]) => ({name,arity:{minimum:1,maximum:1},acceptedValues:choices,metadata:meta('primary')});
const second = {name:'probe',arguments:[{...scalar('path'),required:true}],options:[{name:'--quality',arguments:[scalar('quality',['low','high'])],metadata:meta('advanced')},{name:'--verbose',arguments:[],metadata:meta('advanced')}]};
assert.deepEqual(fields(second).map(f=>f.kind),['text','select','boolean']);
assert.deepEqual(compose({name:'other'},second,{path:'a b','--quality':'high','--verbose':true}).argv,['other','probe','--quality=high','--verbose','--','a b']);
assert.throws(()=>fields({...second,options:[{name:'--new',arguments:[]}]}),/policy/);
const profile = JSON.parse(fs.readFileSync(require('node:path').join(__dirname,'presentation.json'),'utf8'));
const valid = validatePresentation(schema,profile);
for(const cmd of [transcribe,doctor]){
  const expected=fields(cmd).map(f=>f.key).sort();
  for(const view of [null,valid]){
    const plan=presentationPlan(cmd,view);
    assert.deepEqual(plan.flatMap(g=>g.items.map(i=>i.field.key)).sort(),expected);
  }
}
assert.equal(presentationPlan(transcribe,valid)[0].items.find(i=>i.field.key==='--language').config.widget,'suggestions');
const submitted={input:'media a','--transcript-source':'youtube','--audio-out':'a.wav','--force':true};
const before=compose(root,transcribe,submitted);
const custom=validatePresentation(schema,{version:1,title:'Alternative',layout:'single-column',theme:{accent:'#abcdef'},groups:[{label:'Format',fields:['--exporter'],collapsed:false}],fields:{'--exporter':{widget:'radio',choicesLabels:{txt:'T',json:'J'}}}});
assert.equal(presentationPlan(transcribe,custom)[0].items[0].field.key,'--exporter');
assert.deepEqual(compose(root,transcribe,submitted),before);
assert.ok(before.issues.length);
assert.throws(()=>validatePresentation(schema,{version:1,fields:{'--force':{widget:'text'}}}),/Widget/);
assert.throws(()=>validatePresentation(schema,{version:1,fields:{'--exporter':{choicesLabels:{exe:'bad'}}}}),/inconnue/);
assert.throws(()=>validatePresentation(schema,{version:1,theme:{accent:'url(https://example.test)'}}),/Couleur/);
assert.throws(()=>validatePresentation(schema,{version:1,groups:[{label:'Mixed',fields:['--model','input'],collapsed:false}]}),/mélanger/);
assert.throws(()=>validatePresentation(schema,{version:1,groups:[{label:'Duplicate',fields:['input','input'],collapsed:false}]}),/dupliqué/);
assert.throws(()=>validatePresentation(schema,{version:1,fields:{'--language':{default:'fr'}}}),/inconnue/);
assert.throws(()=>validatePresentation(schema,{version:2}),/Version/);
assert.deepEqual(presentationPlan(second).flatMap(g=>g.items.map(i=>i.field.key)).sort(),['--quality','--verbose','path']);
process.stdout.write(JSON.stringify(result.argv));

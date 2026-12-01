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
// Exercise the actual browser wiring with a minimal event-capable DOM double.
const vm=require('node:vm');
function element(tag='div'){
  return {tag,children:[],events:{},attributes:{},value:'',checked:false,textContent:'',
    append(...children){this.children.push(...children);if(this.tag==='select'&&this.children.length===1)this.value=children[0].value;},
    replaceChildren(){this.children=[];this.value=''},
    addEventListener(name,fn){this.events[name]=fn},
    setAttribute(name,value){this.attributes[name]=value},
    fire(name){this.events[name]()}}
}
const ids=['argv','shell','issues','copy','zero','rich','title','subtitle','layout','description','count','groups','tool','command','editor','apply','reset','presentation-status','feedback','load','contract','presentation'];
const nodes=Object.fromEntries(ids.map(id=>[id,element(id==='command'?'select':'div')]));
nodes.contract.textContent=JSON.stringify(schema);nodes.presentation.textContent=JSON.stringify(profile);
const document={getElementById:id=>nodes[id],createElement:tag=>element(tag),documentElement:{style:{setProperty(){}}}};
const context=vm.createContext({document,structuredClone,console});
vm.runInContext(fs.readFileSync(require('node:path').join(__dirname,'renderer.js'),'utf8'),context);
assert.equal(nodes.title.textContent,profile.title);
assert.equal(nodes.command.value,'transcribe');
function walk(node){return [node,...node.children.flatMap(walk)]}
let input=walk(nodes.groups).find(n=>n.id==='field-input');
input.value='media a';input.fire('input');
let radio=walk(nodes.groups).find(n=>n.type==='radio'&&n.name==='field---exporter'&&n.value==='json');
radio.checked=true;radio.fire('change');
const expectedArgv=nodes.argv.textContent;
assert.ok(expectedArgv.includes('--exporter=json'));
nodes.zero.fire('click');
assert.equal(nodes.argv.textContent,expectedArgv);
assert.equal(walk(nodes.groups).find(n=>n.id==='field-input').value,'media a');
assert.equal(walk(nodes.groups).find(n=>n.id==='field---exporter').value,'json');
nodes.rich.fire('click');
assert.equal(nodes.argv.textContent,expectedArgv);
nodes.editor.value=JSON.stringify({version:1,title:'New presentation',layout:'single-column'});
nodes.apply.fire('click');
assert.equal(nodes.title.textContent,'New presentation');
assert.equal(nodes.argv.textContent,expectedArgv);
nodes.editor.value=JSON.stringify({version:1,fields:{'--exporter':{widget:'text'}}});
nodes.apply.fire('click');
assert.match(nodes['presentation-status'].textContent,/Widget/);
assert.equal(nodes.title.textContent,'New presentation');
assert.equal(nodes.argv.textContent,expectedArgv);
nodes.command.value='doctor';nodes.command.fire('change');
assert.equal(nodes.count.textContent,'10 paramètres reflétés');
nodes.command.value='transcribe';nodes.command.fire('change');
assert.equal(nodes.argv.textContent,expectedArgv);
process.stdout.write(JSON.stringify(result.argv));

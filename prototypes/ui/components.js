// Standalone Design study. Geometry is in mm, scaled into BenchView's sample scene.
(() => {
"use strict";
const $ = s => document.querySelector(s), all = s => [...document.querySelectorAll(s)];
const vp = $('#vp'), right = $('#right'), find = $('#find'), menu = $('#menu');
const clone = x=>structuredClone(x), key = 'benchup.components.demo.1';
const bays = [[18,420],[456,480],[954,360]], letters = 'ABC';
const defaults = {gap:3,count:2,depth:400,wood:'oak',open:0,pull:'bar'};
const preset = (name,type,props) => ({name,type,...defaults,...props,expose:['gap','count','depth'],formula:'W / 3'});
const built = {
  drawer:preset('Inset drawer','drawer',{open:55}),
  door:preset('Inset door','door',{count:1,wood:'walnut'}),
  shelf:preset('Adjustable shelf','shelf',{wood:'birch'}),
  bar:preset('Bar pull','hardware',{}),
  knob:preset('Square knob','hardware',{})
};
const initial = () => ({slots:[preset('Walnut drawers','drawer',{wood:'walnut',count:3,open:28}),null,null],models:{},sel:1,add:'drawer',filter:'',display:0,view:'persp'});
let s = initial(), draft=null, hover=-1, undo=[], redo=[];
try {s=JSON.parse(localStorage.getItem(key))||s} catch {}
function persist(){
  try {localStorage.setItem(key,JSON.stringify(s))} catch { $('.project span').textContent='Session only' }
}
function checkpoint(){undo.push(clone(s));redo=[]}
function travel(from,to){
  if(!from.length)return;
  to.push(s);s=from.pop();draft=null;hover=-1;render();
}
const library=()=>({...built,...s.models});
const chosen=()=>library()[s.add];
const current=()=>s.slots[s.sel];
const linked=()=>current()?.link ? s.slots.filter(x=>x?.link===current().link).length : 0;
const hardware=()=>chosen()?.type==='hardware';
const fits=i=>hardware()?['drawer','door'].includes(s.slots[i]?.type):!s.slots[i];
const targets=()=>bays.map((_,i)=>i).filter(fits);
const woods=['oak','walnut','birch'];
const colors={oak:'#e2b780',walnut:'#a36b48',birch:'#f2d6a8',frame:'#d5a773',back:'#b58b62',iron:'#434348',base:'#6c503e'};
const views={persp:[64,20],front:[90,.5],side:[.5,.5],top:[90,89.5]};
const point=(...xyz)=>xyz.map(x=>x/14);
const view=new BenchModel.BenchView(vp,{parts:[],dims:false,fill:.84,
  view:{azimuth:views[s.view][0],elevation:views[s.view][1],pan:[0,-28],...s.camera},
  theme:{colors,stroke:'rgba(60,45,30,.48)',strokeWidth:.75,hoverStroke:'rgba(214,59,50,.6)',
    grid:{minor:'rgba(40,40,40,.06)',major:'rgba(40,40,40,.12)'},shadow:'rgba(60,50,40,.22)'},
  onSelect:id=>{if(!draft && id && !id.startsWith('frame')) select(+id[0])}
});
view.center=point(666,240,340);
benchTheme.bind(view);
function pullWidth(x,w){
  const f=x.formula.trim().replace(/\s/g,'');
  const m=/^W([*/+-])(\d+(?:\.\d+)?)$/i.exec(f);
  if(!m)return Number(f);
  const n=Number(m[2]);
  return Math.round(({'/':w/n,'*':w*n,'+':w+n,'-':w-n})[m[1]]);
}
function instance(i){
  const x=s.slots[i];
  if(draft&&(i===s.sel||draft.shared&&x?.link===current().link))
    return {...x,...(draft.shared?{}:draft),formula:draft.formula,pull:draft.pull,wood:draft.wood,split:draft.split,...Object.fromEntries(Object.keys(labels).filter(k=>!draft.expose.includes(k)).map(k=>[k,draft[k]]))};
  if(i===hover&&s.add)return hardware()?{...x,pull:s.add}:chosen();
  return x;
}
function geometry(){
  let parts=[];
  function box(id,material,x,y,z,w,d,h){
    parts.push({id:id+'-'+parts.length,material,min:point(x,y,z),max:point(x+w,y+d,z+h)});
  }
  box('frame','base',42,30,0,1248,398,66);
  box('frame','frame',0,0,66,1332,480,18);
  box('frame','frame',-8,-5,684,1348,495,26);
  box('frame','back',0,0,84,1332,12,600);
  for(const x of [0,438,936,1314])box('frame','frame',x,12,84,18,468,600);
  bays.forEach(([x,w],i)=>{
    const a=instance(i);
    if(!a)return;
    const {gap:g,count:n,depth:d,wood,type}=a;
    const large=a.split==='large'&&n>1;
    const width=w-2*g,unit=(600-g*(n+1))/(n+Number(large));
    let top=684-g;
    for(let j=0;j<n;j++){
      if(type==='shelf'){
        box(i,wood,x+g,470-d,75+600*(j+1)/(n+1),width,d,18);continue;
      }
      const h=unit*(large&&j===n-1?2:1);
      const z=top-h;
      top=z-g;
      const y=480+(j===0&&type==='drawer'?a.open*d*.007:0);
      if(type==='drawer'){
        box(i,'birch',x+g+12,y-d,z+10,width-24,d-18,9);
        for(const xx of [x+g+12,x+w-g-24])box(i,'birch',xx,y-d,z+19,12,d-18,h-42);
        box(i,'birch',x+g+24,y-d,z+19,width-48,12,h-42);
      }
      box(i+'face',wood,x+g,y-18,z,width,18,h);
      const knob=a.pull==='knob',len=knob?28:pullWidth(a,w);
      const cx=x+w/2,cz=z+h*.58;
      for(const sign of (knob?[0]:[-1,1]))box(i,'iron',cx+sign*len*.36-6,y,cz-6,12,22,12);
      box(i,'iron',cx-len/2,y+22,cz-(knob?14:7),len,12,knob?28:14);
    }
  });
  view.parts=parts;view.render();
}
function outline(i){
  const [x,w]=bays[i];
  return [[x,84],[x+w,84],[x+w,684],[x,684]].map(([a,z])=>view.project(point(a,481,z)).join(',')).join(' ');
}
view.onRender=()=>{
  let overlay='';
  if(s.measure){
    const [x,w]=bays[s.sel];
    const [a,b]=view.project(point(x+w/2,481,755));
    vp.insertAdjacentHTML('beforeend',`<g pointer-events="none"><rect x="${a-43}" y="${b-12}" width="86" height="24" rx="5" fill="var(--panel)"/><text x="${a}" y="${b+4}" text-anchor="middle" fill="var(--accent)">${letters[s.sel]} · ${w} mm</text></g>`);
  }
  bays.forEach(([x,w],i)=>{
    if(s.add&&fits(i)){
      vp.insertAdjacentHTML('beforeend',`<polygon pointer-events="none" points="${outline(i)}" fill="${benchTheme.accent()}" fill-opacity=".09" stroke="${benchTheme.accent()}" stroke-dasharray="6 4" stroke-width="2"/>`);
      const [l,t]=view.project(point(x+w/2,481,384));
      overlay+=`<button class="btn" data-place="${i}" style="left:${l}px;top:${t}px">+ ${letters[i]} · ${w} mm</button>`;
    }else if(!s.add&&(i===s.sel||draft?.shared&&s.slots[i]?.link===current().link)){
      if(!instance(i)||instance(i).type==='shelf')vp.insertAdjacentHTML('beforeend',`<polygon points="${outline(i)}" fill="none" stroke="${benchTheme.accent()}" stroke-width="2"/>`);
      vp.querySelectorAll('[data-part^="'+i+'face"] polygon').forEach(p=>{p.setAttribute('stroke',benchTheme.accent());p.setAttribute('stroke-width','1.8')});
    }
  });
  if($('#targets').dataset.last!==overlay){$('#targets').dataset.last=overlay;$('#targets').innerHTML=overlay}
  vp.classList.toggle('xray',s.display===2);
  if(s.display===1){
    vp.querySelector('defs').insertAdjacentHTML('beforeend','<pattern id="grain" width="90" height="9" patternUnits="userSpaceOnUse"><path d="M0 3Q21 0 45 4T90 3M0 7H90" stroke="#522b18" opacity=".23" fill="none"/></pattern>');
    vp.querySelectorAll('[data-part] polygon').forEach(p=>{const q=p.cloneNode();q.setAttribute('fill','url(#grain)');q.setAttribute('stroke','none');p.after(q)});
  }
};
function thumb(a){
  const c=colors[a.wood];
  let art='';
  if(a.type==='hardware')art=a.name==='Bar pull'?'<path d="M9 30v7m44-16v7M4 31l54-11" stroke="#484344" stroke-width="6"/>':'<path fill="#444" d="M20 17l19-4 6 5v17l-20 4-5-5z"/><path fill="#676361" d="M25 22l20-4v17l-20 4z"/>';
  else if(a.type==='door')art=`<path fill="${c}" d="M13 9l33-6v39l-33 6z"/><path stroke="#373433" stroke-width="3" d="M21 26l17-3"/>`;
  else if(a.type==='shelf')art=[12,29].map(y=>`<g transform="translate(0,${y})"><path fill="${c}" d="M3 0l38-7 18 9v4l-38 7L3 4z"/><path fill="#fff5" d="M3 0l38-7 18 9-38 7z"/></g>`).join('');
  else art=`<path fill="#ecc999" d="M3 12L39 5l20 12v21l-36 7L3 33z"/><path fill="#bb8754" d="M9 13l29-5 15 9-29 6z"/><path fill="${c}" d="M20 23l40-7v23l-40 8z"/><path stroke="#383330" stroke-width="3" d="M31 33l18-3"/>`;
  return `<svg viewBox="0 0 64 52" stroke="#46332388" stroke-linejoin="round" stroke-width=".8">${art}</svg>`;
}
function results(){
  return Object.entries(library()).filter(([id,a])=>find.value.toLowerCase().trim().split(/\s+/).every(q=>(a.name+' '+a.type+' '+a.wood).toLowerCase().includes(q)));
}
function list(){
  $('#parts').innerHTML=['My components','BenchUp','Hardware'].map((name,k)=>{
    const rows=results().filter(([id,a])=>(s.models[id]?0:a.type==='hardware'?2:1)===k);
    if(!rows.length)return '';
    return `<div class="group-h">${name}<span class="count">${rows.length}</span></div>`+rows.map(([id,a])=>`<button draggable="true" class="row library ${id===s.add?'sel':''}" data-add="${id}">${thumb(a)}<span><b></b><small>${k===2?'Fits drawer or door':a.type==='shelf'?'Fits opening depth':a.count+' × '+a.type+' · '+a.gap+' mm gap'}</small></span></button>`).join('');
  }).join('')||'<div class="empty">No matching components</div>';
  const items=library();
  for(const row of all('#parts [data-add]')){
    row.querySelector('b').textContent=items[row.dataset.add].name;
  }
  $('#tree').innerHTML=bays.map(([,w],i)=>`<button class="row ${!s.add&&i===s.sel?'sel':''}" data-select="${i}"><span class="sw" style="background:${colors[s.slots[i]?.wood]||'var(--line)'}"></span><span class="nm"></span><span class="dm">${w} mm</span></button>`).join('');
  all('#tree .nm').forEach((el,i)=>{
    el.textContent=letters[i]+' · '+(s.slots[i]?.name||'Empty opening');
  });
}
// append treats strings as text nodes. Form values never enter the HTML parser.
function el(tag,attrs,...children){
  const node=document.createElement(tag);
  for(const [key,value] of Object.entries(attrs))node.setAttribute(key,value);
  node.append(...children);
  return node;
}
const div=(cls,...children)=>el('div',{class:cls},...children);
const btn=(act,label,primary=false)=>el('button',{class:primary?'btn primary':'btn','data-act':act},label);
const note=t=>div('note',t);
const card=(title,...body)=>div('card',...(title?[el('h3',{},title)]:[]),...body);
const title=(name,badge,info)=>card('',div('title-input',name),div('sub',el('span',{class:'tag'},badge),info));
const labels={gap:'Gap',count:'Repeat',depth:'Depth'};
const ranges={gap:[1,18],count:[1,5],depth:[150,450]};
function fields(x){
  const keys=x.type==='door'?['gap']:x.expose;
  const dims=keys.map(id=>{
    const [min,max]=ranges[id];
    return div('dim',el('label',{for:id},labels[id]),
      el('input',{id,'aria-label':labels[id],type:'number',min,max,value:x[id]}));
  });
  return div('card',el('h3',{},'Fit ',el('span',{},'mm')),div('dims',...dims),el('div',{class:'note',id:'size'}));
}
function finish(x){
  const choices=woods.map(m=>el('button',{class:x.wood===m?'on':'','data-wood':m},m[0].toUpperCase()+m.slice(1)));
  return div('field',el('label',{},'Material'),div('segs',...choices));
}
const field=(label,control)=>div('field',el('label',{for:control.id},label),control);
function selectField(label,id,options){
  const control=el('select',{id,class:'select'},...options.map(([value,text])=>el('option',{value},text)));
  control.value=draft[id]||options[0][0];
  return field(label,control);
}
function commands(){
  if(draft)return [['cancel','Cancel','undo']];
  if(!current())return inserts();
  return [
    ...(current().type==='drawer'?[['toggle',current().open?'Close drawer':'Open drawer','move'],['create','Save as component…','cube']]:[]),
    ...(current().link?[['edit','Edit shared model…','draw'],['unlink','Make unique','copy']]:[]),
    ['remove','Remove from opening','undo']
  ];
}
function inserts(){return [['drawer','Insert drawer','cube'],['door','Insert door','panel'],['shelf','Insert shelves','board']]}
function editor(){
  const controls=Object.keys(labels).map(k=>{
    const check=el('input',{'data-expose':k,type:'checkbox'});
    check.checked=draft.expose.includes(k);
    return el('label',{style:'display:block;margin:8px 0'},check,' '+labels[k]+' · '+draft[k]+(k==='count'?'':' mm'));
  });
  return [
    title(draft.shared?'Edit shared model':'Create component',draft.shared?linked()+' linked':'From selection','Opening '+letters[s.sel]),
    card('Model name',el('input',{class:'title-input',id:'name',maxlength:35,value:draft.name}),finish(draft)),
    card('Instance controls',...controls,note('Unchecked values stay fixed across copies.')),
    card('Constraints',note('Width and height follow the opening.'),
      selectField('Fronts','split',[['equal','Equal heights'],['large','Bottom × 2']]),
      selectField('Hardware','pull',[['bar','Bar pull'],['knob','Square knob']]),
      el('div',{id:'rule'},field('Pull length',el('input',{class:'select formula',id:'formula',value:draft.formula})),
        note('W = opening width in mm. Try W / 2 or 160.')),
      el('div',{id:'calc',class:'note'})),
    card('',draft.shared?note('Finish, hardware and fixed values update all linked openings. Exposed values stay local.'):'',
      div('actions',btn('save',draft.shared?'Update '+linked()+' linked':'Save model',true),btn('cancel','Cancel')))
  ];
}
function inspector(){
  const x=chosen()||current(),i=s.sel,w=bays[i][1];
  if(draft)return editor();
  if(!x)return [title('Opening '+letters[i],'Empty',w+' × 600 × 468 mm'),card('Add component',...inserts().map(([id,name])=>btn(id,name)))];
  const header=title(x.name,s.add?'Preview':x.link?'This instance':x===s.slots[0]?'Assembly':'This opening',
    s.add?(s.models[s.add]?'My components':'BenchUp'):'Opening '+letters[i]+' · '+w+' mm');
  if(s.add){
    const openings=targets();
    const cards=[header,card(hardware()?'Attach to':'Fit to opening',
      note(openings.length?(hardware()?'Replace hardware here only. Editing shared hardware later resets this choice.':'Drag from the library or choose an opening. Width and height adapt automatically.'):'No compatible opening. Remove a component or choose another item.'),
      ...openings.map(j=>btn('place'+j,letters[j]+' · '+bays[j][1]+' × 600 mm',j===openings[0])),btn('cancel','Cancel'))];
    if(!hardware())cards.push(card('Starting values',note(x.type==='door'?'Single front':x.count+' × '+x.type+' · '+x.depth+' mm deep'),note(x.gap+' mm gap · '+x.wood)));
    const source=s.slots[0];
    if(!source?.link&&source?.type==='drawer')cards.push(card('My components',note('Reuse an assembly from this project.'),btn('source','Select '+source.name)));
    return cards;
  }
  return [header,fields(x),
    card('Appearance',x.link?note('Shared finish · '+x.wood):finish(x),
      x.type==='drawer'?field('Open top',el('input',{id:'open',type:'range',min:0,max:100,value:x.open})):'',
      x.type!=='shelf'?note('Hardware · '+built[x.pull].name):''),
    card(x.link?'Shared model · '+linked()+' linked':'Component',
      ...commands().filter(([a])=>a!=='toggle').map(([a,n])=>btn(a,n,a==='create'&&!x.link)))];
}
function validate(){
  const lengths=bays.map(([,w])=>pullWidth(draft,w));
  const ok=draft.name.trim()&&(draft.pull==='knob'||lengths.every(l=>l>=45&&l<=280));
  $('#rule').hidden=draft.pull==='knob';
  $('#calc').textContent=!draft.name.trim()?'Enter a name.':!ok?'Use a length of 45–280 mm for every opening.':draft.pull==='knob'?'Fixed · 28 mm':lengths.map((l,i)=>letters[i]+' = '+l+' mm').join(' · ');
  $('#calc').classList.toggle('error',!ok);
  $('[data-act=save]').disabled=!ok;
  if(ok)geometry();
  return ok;
}
function size(){
  if(!$('#size'))return;
  const {count:n,gap:g,type,split}=current();
  $('#size').textContent=(type==='shelf'?'Shelf':split==='large'&&n>1?'Top front':'Front')+' · '+(bays[s.sel][1]-2*g)+' × '+(type==='shelf'?18:+((600-g*(n+1))/(n+Number(split==="large"&&n>1))).toFixed(2))+' mm';
}
function render(){
  menu.classList.remove('open');
  find.value=s.filter;list();
  right.replaceChildren(...inspector());
  $('#hint').innerHTML=draft?'Preview changes · <kbd>Esc</kbd> Cancel':s.add?'Choose a highlighted '+(hardware()?'front':'opening')+' · <kbd>Esc</kbd> Cancel':'Drag to orbit · Scroll to zoom · Right-click for actions';
  $('#tools').innerHTML=[['select','Select'],['cube','Library'],'|',['move','Open'],['array','Repeat'],['measure','Measure'],'|',['undo','Home']].map(t=>t==='|'?'<span class="tool-sep"></span>':`<button class="tool ${t[0]==='measure'&&s.measure||t[0]===(s.add?'cube':'select')?'on':''}" data-act="${t[0]}">${icon(t[0],20)}<span>${t[1]}</span></button>`).join('');
  all('#views button').forEach(b=>b.classList.toggle('on',s.view===b.dataset.v));
  all('#display button').forEach((b,i)=>b.classList.toggle('on',i===s.display));
  $('#undo').disabled=!undo.length;$('#redo').disabled=!redo.length;
  if(draft)validate();else {size();geometry()}
  persist();
}
function select(i){s.add=null;s.sel=i;draft=null;hover=-1;render()}
function begin(id){
  draft=null;s.add=id;hover=-1;render();
}
function place(i){
  if(!s.add||i<0||!fits(i))return;
  checkpoint();
  if(hardware()){
    s.slots[i].pull=s.add;
  }else{
    s.slots[i]=clone(chosen());
    if(s.models[s.add])s.slots[i].link=s.add;
  }
  select(i);
}
function save(){
  if(!validate())return;
  checkpoint();
  const {shared,...model}=draft;
  const id=shared?current().link:'home'+Date.now();
  model.name=model.name.trim();
  if(model.pull==="knob")model.formula="W / 3";
  delete model.link;
  s.models[id]={...model,open:0};
  s.slots.forEach((x,i)=>{
    if(shared?x?.link===id:i===s.sel){
      const copy={...model,link:id,open:x.open};
      model.expose.forEach(k=>copy[k]=x[k]);s.slots[i]=copy;
    }
  });
  s.filter='';draft=null;render();
}
function camera(v){
  s.view=v;delete s.camera;
  const [azimuth,elevation]=views[v];
  view.animateTo({azimuth,elevation,zoom:1});
  all('#views button').forEach(b=>b.classList.toggle('on',b.dataset.v===v));persist();
}
function action(a){
  if(a==='cancel'||a==='select')return select(s.sel);
  if(a==='reset'){checkpoint();s={...initial(),models:s.models};draft=null;hover=-1;camera('persp');render();return}
  if(a==='undo')return camera('persp');
  if(a==='source')return select(0);
  if(a==='library'||a==='cube'){s.filter='';begin('drawer');find.focus();return}
  if(a.startsWith('place'))return place(+a.at(-1));
  if(built[a]){begin(a);return place(s.sel)}
  if(a==='save')return save();
  if(a==='measure'){
    s.measure=!s.measure;render();return;
  }
  if(draft)return;
  if(a==='move'||a==='array'){
    const i=s.slots.findIndex(x=>x?.type==='drawer');
    if(current()?.type!=='drawer'&&i<0)return begin('drawer');
    select(current()?.type==='drawer'?s.sel:i);
    if(a==='array'){if($('#count'))$('#count').select();return}
    a='toggle';
  }
  if(a==='create'||a==='edit'){
    draft={...clone(a==='edit'?s.models[current().link]:current()),shared:a==='edit'};
    render();$('#name').select();return;
  }
  checkpoint();
  if(a==='toggle')current().open=current().open?0:75;
  if(a==='unlink'){delete current().link;current().expose=defaultsKeys()}
  if(a==='remove')s.slots[s.sel]=null;
  render();
}
function defaultsKeys(){return Object.keys(labels)}
document.addEventListener('click',e=>{
  menu.classList.remove('open');
  const b=e.target.closest('button');if(!b)return;
  const d=b.dataset;
  if(d.act)action(d.act);
  if(d.add)begin(d.add);
  if(d.place!==undefined)place(+d.place);
  if(d.select!==undefined)select(+d.select);
  if(d.v)camera(d.v);
  if(b.closest('#display')){s.display=all('#display button').indexOf(b);render()}
  const wood=woods.find(m=>m===d.wood);
  if(wood){
    if(!draft)checkpoint();
    (draft||current()).wood=wood;render();
  }
});
$('#undo').onclick=()=>travel(undo,redo);
$('#redo').onclick=()=>travel(redo,undo);
find.oninput=()=>{s.filter=find.value;list();persist()};
find.onkeydown=e=>{if(e.key==='Enter'&&results().length===1)begin(results()[0][0])};
let activeInput;
right.onfocusin=()=>activeInput=null;
right.oninput=e=>{
  const b=e.target,k=b.id;
  if(draft){
    if(b.dataset.expose)draft.expose=Object.keys(labels).filter(key=>right.querySelector('[data-expose='+key+']').checked);
    else if(k==='name')draft.name=b.value;
    else if(k==='formula')draft.formula=b.value;
    else if(k==='pull')draft.pull=b.value==='knob'?'knob':'bar';
    else if(k==='split')draft.split=b.value==='large'?'large':'equal';
    validate();return;
  }
  if(k!=='open'&&!Object.hasOwn(labels,k))return;
  if(!b.validity.valid||!b.value){$('#size').textContent='Enter '+b.min+'–'+b.max;return}
  if(activeInput!==b){checkpoint();activeInput=b}
  current()[k]=+b.value;geometry();size();persist();
  $('#undo').disabled=false;$('#redo').disabled=true;
};
right.onfocusout=e=>{
  if(e.target.type==='number'&&current()){e.target.value=current()[e.target.id];size()}
};
function hit(e,indices=targets()){
  const button=e.target.closest('[data-place]');
  if(button)return +button.dataset.place;
  const r=vp.getBoundingClientRect();
  const p=new DOMPoint(e.clientX-r.x,e.clientY-r.y);
  return indices.find(i=>{
    const poly=document.createElementNS(vp.namespaceURI,'polygon');
    poly.setAttribute('points',outline(i));vp.append(poly);
    const inside=poly.isPointInFill(p);poly.remove();return inside;
  })??-1;
}
const main=$('main');
$('#parts').ondragstart=e=>{
  const b=e.target.closest('[data-add]');if(!b)return;
  e.dataTransfer.setData('text/plain',b.dataset.add);
  s.add=b.dataset.add;draft=null;geometry();
};
main.ondragover=e=>{
  if(!s.add)return;
  e.preventDefault();const i=hit(e);
  if(hover!==i){hover=i;geometry()}
  e.dataTransfer.dropEffect=i>=0?'copy':'none';
};
main.ondrop=e=>{e.preventDefault();place(hit(e))};
document.ondragend=()=>{hover=-1;render()};
vp.addEventListener('pointerdown',e=>{
  if(e.button!==0){e.stopImmediatePropagation();return}
  if(!s.add&&!draft){
    const i=hit(e,[0,1,2]);
    if(i>=0&&!s.slots[i])select(i);
  }
  if(s.add){
    const i=hit(e);
    if(i>=0){e.stopImmediatePropagation();place(i)}
  }
},true);
vp.addEventListener('pointerup',()=>{s.camera=clone(view.view);persist()});
vp.addEventListener('wheel',()=>{s.camera=clone(view.view);persist()});
function context(e,i){
  e.preventDefault();
  if(!draft)select(i);
  menu.innerHTML=commands().map(([a,n,ic])=>`<button class="stagex" data-act="${a}">${icon(ic,16)}${n}</button>`).join('');
  menu.classList.add('open');
  menu.style.left=Math.min(innerWidth-245,e.clientX)+'px';
  menu.style.top=Math.min(innerHeight-menu.offsetHeight-10,e.clientY)+'px';
}
main.oncontextmenu=e=>{
  const part=e.target.closest('[data-part]')?.dataset.part;
  const i=part&&!part.startsWith('frame')?+part[0]:hit(e,[0,1,2]);
  context(e,i>=0?i:s.sel);
};
$('#tree').oncontextmenu=e=>{const b=e.target.closest('[data-select]');if(b)context(e,+b.dataset.select)};
document.addEventListener('keydown',e=>{
  if(e.key==='Escape'){
    if(menu.classList.contains('open'))menu.classList.remove('open');
    else select(s.sel);
  }
  if(e.target.matches('input'))return;
  if((e.ctrlKey||e.metaKey)&&e.key==='z'){e.preventDefault();e.shiftKey?travel(redo,undo):travel(undo,redo)}
});
$('[title="Search commands"]').onclick=()=>find.focus();
$('.hdr-actions .btn').onclick=()=>{
  const link=document.createElement('a');
  link.href=URL.createObjectURL(new Blob([new XMLSerializer().serializeToString(vp)],{type:'image/svg+xml'}));
  link.download='Studio-cabinet.svg';link.click();setTimeout(()=>URL.revokeObjectURL(link.href),1000);
};
hydrateIcons();render();
})();

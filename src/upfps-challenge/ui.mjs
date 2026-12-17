import {MODES,MAX,board,player,add,decode,encode} from './core.mjs'
import {community} from './community.mjs'
import {rewardText} from './themes.mjs'
import {describe,draw,formats} from './card.mjs'
import {dict} from './i18n.mjs'
import {sample} from './samples.mjs'

const escapeText=s=>String(s??'').replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;').replaceAll('"','&quot;').replaceAll("'",'&#39;')
const icon='<svg width="32" height="32" viewBox="0 0 24 24" aria-hidden="true"><rect width="24" height="24" rx="6" fill="#b8f34a"/><path d="M13 2 4 14h7l-1 8 9-12h-7z" transform="translate(2.4 2.4) scale(.8)" fill="#0e1013"/></svg>'
const btn=(a,s,cl='',attrs='')=>`<button type="button" class="${cl}" data-a="${a}" ${attrs}>${s}</button>`
const opt=(active)=>`aria-pressed="${!!active}"`
const field=(key,label,value='',attrs='')=>`<label>${label}<input name="${key}" value="${escapeText(value)}" ${attrs}></label>`
const language=s=>Object.hasOwn(dict,s?.slice(0,2))?s.slice(0,2):'en'
const loadPng=c=>new Promise((resolve,reject)=>c.toBlob(blob=>blob?resolve(blob):reject(Error('PNG')),'image/png'))
const fonts=async()=>{if(document.fonts)await Promise.all(['800 30px Unbounded','600 20px "JetBrains Mono"','700 20px Inter'].map(s=>document.fonts.load(s,'AaЯя025+¿').catch(()=>{})))}
export function mount(root,options={}){
 const shadow=root.shadowRoot||root.attachShadow({mode:'open'})
 const style=options.css?document.createElement('style'):document.createElement('link')
 if(options.css)style.textContent=options.css
 else {style.rel='stylesheet';style.href=options.cssUrl||new URL('./ui.css',import.meta.url).href}
 const host=document.createElement('div')
 host.className='panel'
 shadow.replaceChildren(style,host)
 const bridge=options.bridge||{},fixed=!!options.run?.app
 let lang=language(options.lang||navigator.language),t=dict[lang],mode='gain',format='wide'
 let prior=null,current=null,view='form',prefill=options.run||{},lastError='',version=0,dead=false,scenario='demoWin'
 const $=s=>host.querySelector(s)
 function say(s){const o=$('[role=status]');if(o)o.textContent=s}
 const note=e=>t[({alias:'nameError',game:'gameError'})[e.message]||e.message]||t.invalid
 function init(){
  mode='gain';lastError='';prefill=options.run||{};prior=null;current=null;view='form'
  try{
   if(options.preview&&options.demoBoard){current=board({...options.demoBoard,demo:true,lang});view='result'}
   else if(options.invite){
    prior=decode(options.invite);mode=prior.mode
    if(!options.lang)lang=prior.lang
    current={...prior,lang};view='result'
   }else if(options.run){
    current=board({game:prefill.game,seconds:prefill.seconds,players:[player(prefill)],mode,lang})
    view='result'
   }else if(options.demo){current=sample(scenario,lang);view='result'}
  }catch{lastError='invalid'}
  render()
 }
 const switcher=()=>`<div class="selects"><select aria-label="Language" data-switch="lang">${Object.keys(dict).map(l=>`<option value="${l}" ${l===lang?'selected':''}>${l.toUpperCase()}</option>`).join('')}</select>${options.close?btn('close','×','close',`aria-label="${t.close}"`):''}</div>`
 const modes=()=>`<div class="choices modes">${MODES.map(id=>btn('mode-'+id,t[id],'',opt(mode===id))).join('')}</div><p class="hint">${t[mode+'Tip']}</p>`
 const importer=()=>`<details class="import"><summary>${t.paste}</summary><form data-form="invite"><label>${t.load}<input name="link" dir="ltr" autocomplete="off" maxlength="512" placeholder="https://upfps.com/challenge/#u1.…" required></label>${btn('load',t.load,'soft')}<div class="bad" role="alert"></div></form></details>`
 const demoPicker=()=>`<div class="examples"><label>${t.change}<select data-switch="scenario">${['demoWin','demoSolo','demoFlat','demoMixed','demoLoss'].map(v=>`<option value="${v}" ${v===scenario?'selected':''}>${t[v]}</option>`).join('')}</select></label><select aria-label="${t.game}" data-switch="game">${['CS2','Minecraft','Valorant','GTA V','Dota 2','Fortnite','Rust','War Thunder','Forza Horizon 5','Apex Legends'].map(v=>`<option ${v===current.game?'selected':''}>${v}</option>`).join('')}</select>${btn('start',t.clear,'lime')}</div>`
 function form(){
  const p=prefill
  const locked=fixed||prior
  const attr='required type="number" step="0.01" min="0.01" max="9999" inputmode="decimal"'+(fixed?' readonly':'')
  return `<div class="layout"><div class="sheet">
   <h2>${prior?t.respond:t.entry}</h2>
   ${prior?`<p>${t.replyTip}</p>`:''}
   <form data-form="player" autocomplete="off">
    <div class="inputs">${field('game',t.game,prior?.game??p.game,`required maxlength="42" placeholder="CS2" ${locked?'readonly':''}`)}${field('seconds',t.time,prior?.seconds??p.seconds??60,`type="number" min="1" max="3600" required ${locked?'readonly':''}`)}</div>
    ${field('alias',t.alias,p.alias,`maxlength="12" placeholder="${t.optional}"`)}
    <div class="inputs">${['before','after'].map((k,i)=>`<fieldset><legend>${i?t.post:t.pre}</legend>${field(k,t.avg,p[k],attr)}${field(i?'lowAfter':'lowBefore','1% low',p[i?'lowAfter':'lowBefore'],attr)}</fieldset>`).join('')}</div>
    <p class="hint">${t.privacy}</p><div class="bad" role="alert">${lastError?t[lastError]:''}</div>
    <div class="buttons"><button class="lime" type="submit">${prior?t.responded:t.make}</button>${current?btn('back',t.back):''}</div>
   </form></div>
   <div class="side"><div class="sheet"><h3>${prior?t.versus:t.choose}</h3>
    ${prior?scoreboard(describe({...prior,lang})):modes()}<p>${t.rule}</p></div>
    ${!prior?importer()+(!fixed?btn('demo',t.demo,'soft'):''):btn('start',t.new)}
    ${options.landing?`<a href="/${lang==='ru'?'':lang+'/'}download/" target="_blank" rel="noopener">${t.get}</a>`:''}</div></div>`
 }
 function scoreboard(d){
  return `<div class="board"><div class="row cap"><span>${t.rank}</span><span>${escapeText(d.b.game)} · ${d.b.seconds} ${t.sec}</span><span>${t[d.b.mode]}</span></div>${d.rows.map(p=>`<div class="row ${p.index===d.n-1?'mine':''}"><b>${d.n===1?'—':'#'+p.rank}</b><span>${escapeText(d.name(p))}</span><strong>${d.value(p)}</strong></div>`).join('')}</div>`
 }
 function result(){
  const d=describe(current),fromLink=!!(prior&&current.players.length===prior.players.length),canReply=d.n<MAX&&(!fixed||fromLink)
  const canEdit=!fromLink&&!current.demo
  return `${current.demo?demoPicker():''}
    <div class="layout"><div class="left">
     <div class="choices formats">${Object.entries(formats).map(([fmt,[w,h]])=>btn('format-'+fmt,t[fmt]+' <small>'+({wide:'16:9',feed:'4:5',story:'9:16'}[fmt])+'</small>','',opt(format===fmt))).join('')}</div>
     <div class="show ${format}"><canvas aria-label="${escapeText(d.caption)}" role="img"></canvas></div>
     <div class="buttons">${fromLink&&canReply?btn('reply',t.respond,'lime'):''}${btn('save',t.save,fromLink&&canReply?'':'lime')}${btn('image',t.copyImg)}${navigator.share&&!bridge.save?btn('native',t.share):''}</div>
     <div class="notice" role="status" aria-live="polite"></div>
     <div class="sheet post"><h3>${t.caption}</h3>
     <textarea readonly aria-label="${t.caption}" rows="5">${escapeText(d.text)}</textarea>
     <div class="buttons">${btn('text',t.copyTxt,'soft')}${btn('url',t.copyURL)}${btn('tg','Telegram')}</div>
     <p class="hint">${t.shareNote}</p></div>
    </div><div class="side">
     <div class="sheet"><h3>${t.choose}</h3>${modes()}${d.awards.length>1?`<label>${rewardText(lang)[5]}<select class="prize" data-switch="award">${d.awards.map(v=>`<option ${v===d.award?'selected':''}>${v}</option>`).join('')}</select></label>`:''}<h3>${t.versus}</h3>${scoreboard(d)}
     <p class="hint">${d.n===1?t.badgeHelp:t.condition}</p>
     <div class="buttons">${canReply?btn('reply',fromLink?t.responded:t.newReply,'soft'):fixed&&canEdit?'':btn('start',t.new,'lime')}${canEdit?btn('edit',t.edit):''}</div>
     </div>${importer()}
     ${!fromLink&&!current.demo?btn('postResult',community[lang].add,'soft'):''}
     <div class="buttons">${canReply&&!current.demo?btn('start',t.new):''}${options.landing?`<a href="/${lang==='ru'?'':lang+'/'}download/" target="_blank" rel="noopener">${t.get}</a>`:''}</div>
    </div></div>`
 }
 function render(){
  const id=++version
  t=dict[lang];host.lang=lang
  if(current)current={...current,lang,mode}
  host.innerHTML=`<header><div class="brand">${icon}UpFPS <i>/</i> <span>${t.title}</span></div>${switcher()}</header>
   <div class="intro"><h1>${view==='result'&&prior&&prior.players.length===current?.players.length?t.respond:t.hero}</h1>
   <p>${current?.demo?t.demoLine:prior?t.replyTip:t.lead}</p></div>
   ${view==='form'?form():result()}
   <details class="rules"><summary>${t.how}</summary><p>${t.steps}</p><p>${t.rule} ${t.condition}</p><p>${t.privacy}</p></details>
   ${options.preview?`<p class="hint">${t.check}</p>`:''}`
  if(view==='result'){
   const canvas=$('canvas')
   draw(canvas,current,format)
   fonts().then(()=>{if(!dead&&id===version)draw(canvas,current,format)})
  }
 }
 function cacheFields(){
  const el=$('form[data-form=player]')
  if(el)prefill={...prefill,...Object.fromEntries(new FormData(el))}
 }
 function submit(e){
  e.preventDefault()
  const form=e.target,data=Object.fromEntries(new FormData(form))
  try{
   if(form.dataset.form==='invite'){
    const q=decode(data.link)
    if(fixed&&(q.demo||q.players.length>=MAX))throw Error(q.demo?'invalid':'capacity')
    if(fixed)add(q,options.run)
    prior=q;mode=q.mode;current=q;view='result';prefill=options.run||{};scenario='demoWin'
   }else{
    const v=fixed?{...options.run,alias:data.alias}:{game:data.game,seconds:+data.seconds,alias:data.alias,before:+data.before,after:+data.after,lowBefore:+data.lowBefore,lowAfter:+data.lowAfter}
    current=prior?add({...prior,lang,mode},v):board({game:v.game,seconds:v.seconds,players:[v],mode,lang})
    prefill=v;view='result'
   }
   lastError='';render();host.scrollIntoView({block:'start'})
  }catch(err){form.querySelector('[role=alert]').textContent=note(err)}
 }
 async function share(action){
  const d=describe(current),canvas=$('canvas')
  const file='UpFPS-'+d.b.mode+'-'+format+'.png'
  const text=d.text
  try{
   if(action==='postResult'){
    const own={...current,players:[current.players.at(-1)]}
    if(options.publish)return options.publish(own)
    const target='https://upfps.com/'+(lang==='ru'?'':lang+'/')+'results/#submit='+encode(own)
    if(bridge.open)await bridge.open(target)
    else window.open(new URL(target).pathname+new URL(target).hash,'_blank','noopener,noreferrer')
    return
   }
   if(action==='tg'){
    const target='https://t.me/share/url?url='+encodeURIComponent(d.link)+'&text='+encodeURIComponent(d.caption)
    if(bridge.open)await bridge.open(target);else window.open(target,'_blank','noopener,noreferrer')
    return
   }
   if(action==='save'){
    const blob=await loadPng(canvas)
    if(bridge.save)await bridge.save(new Uint8Array(await blob.arrayBuffer()),file)
    else{const a=document.createElement('a');a.href=URL.createObjectURL(blob);a.download=file;a.click();setTimeout(()=>URL.revokeObjectURL(a.href),30000)}
    say(t.saved);return
   }
   if(action==='native'){
    const f=new File([await loadPng(canvas)],file,{type:'image/png'})
    await navigator.share(navigator.canShare?.({files:[f]})?{files:[f],text}:{text});return
   }
   if(action==='image'){
    if(bridge.copy)await bridge.copy(new Uint8Array(await (await loadPng(canvas)).arrayBuffer()))
    else await navigator.clipboard.write([new ClipboardItem({'image/png':loadPng(canvas)})])
   }else{
    const s=action==='url'?d.link:text
    if(bridge.copyText)await bridge.copyText(s);else await navigator.clipboard.writeText(s)
   }
   say(t.done)
  }catch(err){
   if(err.name==='AbortError')return
   const el=$('textarea')
   if(action==='text'||action==='url'){el.focus();el.select();if(action==='url')el.setSelectionRange(el.value.lastIndexOf(d.link),el.value.length)}
   say(action==='save'?t.fail:t.fallback)
  }
 }
 function click(e){
  const k=e.target.closest('button[data-a]')?.dataset.a
  if(!k)return
  if(k==='close')return options.close?.()
  if(k==='load')return e.target.closest('form').requestSubmit()
  if(k.startsWith('mode-')){cacheFields();mode=k.slice(5)}
  else if(k.startsWith('format-'))format=k.slice(7)
  else if(k==='start'){prior=null;current=null;prefill=options.run||{};view='form';lastError=''}
  else if(k==='back'){view='result'}
  else if(k==='reply'){
   if(fixed){try{add(current,options.run)}catch(e){say(note(e));return}}
   prior=current;prefill=options.run||{game:prior.game,seconds:prior.seconds};view='form'
  }
  else if(k==='edit'){
   prefill={game:current.game,seconds:current.seconds,...current.players.at(-1)}
   prior=current.players.length>1?{...current,players:current.players.slice(0,-1)}:null
   view='form'
  }
  else if(k==='demo'){current=sample('demoWin',lang);mode='gain';scenario='demoWin';prior=null;view='result'}
  else return share(k)
  render()
  if(['start','reply','back','edit','demo'].includes(k))host.scrollIntoView({block:'start'})
  else $(`[data-a="${k}"]`)?.focus({preventScroll:true})
 }
 function change(e){
  const el=e.target
  if(el.dataset.switch==='lang'){cacheFields();lang=language(el.value);render()}
  if(el.dataset.switch==='scenario'){scenario=el.value;prior=null;current={...sample(scenario,lang),game:current.game};render()}
  if(el.dataset.switch==='game'){current.game=el.value;render()}
  if(el.dataset.switch==='award'){current.award=el.value;render()}
 }
 host.addEventListener('click',click);host.addEventListener('submit',submit);host.addEventListener('change',change)
 init()
 return ()=>{dead=true;host.removeEventListener('click',click);host.removeEventListener('submit',submit);host.removeEventListener('change',change);shadow.replaceChildren()}
}
export function openDialog(options={}){
 const dialog=document.createElement('dialog'),root=document.createElement('div')
 dialog.className='ufx-dialog';dialog.setAttribute('aria-label','UpFPS')
 dialog.append(root);document.body.append(dialog)
 const dispose=mount(root,{...options,close:()=>dialog.close()})
 dialog.addEventListener('close',()=>{dispose();dialog.remove()},{once:true})
 dialog.addEventListener('click',e=>{if(e.target===dialog)dialog.close()})
 dialog.showModal();return ()=>dialog.close()
}


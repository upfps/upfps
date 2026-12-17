import {author} from './author.mjs'
import {stats} from './core.mjs'
import {socialCopy} from './social-copy.mjs'

const paths={
 arrow:'M6 18 18 6M6 6h12v12',
 right:'M5 12h14m-6-6 6 6-6 6',
 close:'m6 6 12 12M6 18 18 6',
 heart:'M12 20 3.8 12C-1 6 7 0 12 6c5-6 13 0 8.2 6Z',
 duel:'m3 3 4 1 11 12-2 2L4 7zM14 20l6-6m-2 4 3 3M14.4 8.6 18 4l3-1-1 4-4.3 4.3M3 21l6-6m-5-1 6 6',
 trophy:'M7 3h10v6a5 5 0 0 1-10 0zM7 5H3v2q0 5 5 5m9-7h4v2q0 5-5 5M12 14v5m-5 2h10m-8-2h6',
 star:'m12 2 3 6.3 7 1-5 4.9 1.2 7L12 18l-6.2 3.2 1.2-7-5-4.9 7-1z',
 gift:'M3 9h18v4H3zm2 4v8h14v-8M12 9v12m0-12c-10 0-7-9-3-6q2 1 3 6c10 0 7-9 3-6q-2 1-3 6Z',
 copy:'M9 9h11v12H9zM5 15H3V3h11v2',
 coin:'M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0ZM8 8h8m-4 0v9m-5-6q5 2 10 0',
 down:'m6 9 6 6 6-6',
 globe:'M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0ZM3 12h18M12 3q-8 9 0 18 8-9 0-18Z'
}
export const sicon=(id,size=18)=>`<svg aria-hidden="true" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round"><path d="${paths[id]}"/></svg>`
// Pixel-art bakery pickup, drawn on an integer grid. No external images.
export function snack(lang){
 const shape=lang==='ru'?`<path fill="#703b21" d="M4 23v-6h2v-3h3v-2h4V9h5V7h6V6h6v2h3v7h-2v3h-3v2h-4v2h-4v2h-5v1H7v-2Z"/>
 <path fill="#d87922" d="M4 20v-4h2v-3h3v-2h4V8h5V6h5V5h6v1h3v7h-2v3h-3v2h-4v2h-5v2h-6v1H7v-1H5v-2Z"/>
 <path fill="#fcb944" d="M5 19v-3h2v-3h3v-2h3V9h5V7h5V6h6v1h2v4h-2v2h-2v2h-4v2h-4v2h-6v2H7v-2Z"/>
 <path fill="#ffe490" d="M6 17v-2h2v-2h3v-1h2v2h-2v1H9v2ZM14 12V9h4V8h3v2h-3v1h-2v1ZM23 8V6h6v1h1v2h-3V8Z"/>
 <path fill="#a9541e" d="M10 12h3v1h2v2h1v3h-2v-2h-2v-2h-2ZM16 9h3v1h2v2h1v3h-2v-2h-2v-2h-2ZM22 6h2v1h2v2h1v3h-2v-2h-1V8h-2Z"/>`:
 `<path fill="#ab5625" d="M6 11h20v2h5v7h-5v2h-4v2H10v-2H8v-3H6Zm20 4v3h3v-3Z" fill-rule="evenodd"/><path fill="#ffb747" d="M7 11h18v8h-2v2h-3v1h-9v-2H9v-2H7Z"/><path fill="#ffe49a" d="M6 10h20v3H6Zm4 4h3v5h-3Z"/><path fill="#ffcf88" d="M11 8V5h2V2h2v4h-2v2Zm6 1V6h2V3h2v4h-2v2Z"/>`
 return `<svg class="snack" viewBox="0 0 39 30" shape-rendering="crispEdges" aria-hidden="true"><path fill="#100b04" opacity=".6" d="M5 26h25v2H5z"/>${shape}<path fill="#ffe390" d="M5 5h1V3h1v2h2v1H7v2H6V6H4V5ZM33 20h2v-2h1v2h2v1h-2v2h-1v-2h-2Z"/><path fill="#ec993b" d="M29 24h2v2h-2zM3 10h1v1H3zM34 4h2v2h-2z"/></svg>`
}
const preference='upfps.hideThanks.v1'
function hidden(){try{return localStorage.getItem(preference)==='yes'}catch{return false}}
function keep(val){try{if(val)localStorage.setItem(preference,'yes');else localStorage.removeItem(preference)}catch{}}
export function localPage(lang,path=''){return 'https://upfps.com/'+(lang==='ru'?'':lang+'/')+path}
export function socialState(lang,run){
 const l=Object.hasOwn(socialCopy,lang)?lang:'en',t=socialCopy[l]
 if(!run)return {positive:false,title:t.web,desc:t.desc}
 const x=stats(run),positive=x.gain>=0&&x.low>=0&&(x.gain>0||x.low>0)
 const num=n=>new Intl.NumberFormat(l,{maximumFractionDigits:2}).format(n)
 const diff=Number((run.after-run.before).toFixed(2))
 return {positive,title:!positive?'':x.gain>0?t.bread.replace('{n}',num(diff)):t.low,
  desc:positive?t.better.replace('{gain}',x.gain>0?'+'+num(x.gain)+'%':'+'+num(x.low)+'% 1% low'):t.neutral}
}
export function mountSocial(root,opts={}){
 const lang=(opts.lang||'ru').slice(0,2),t=socialCopy[lang]||socialCopy.en
 const mode=opts.mode||'web',state=socialState(lang,opts.run),desktop=mode==='desktop'
 const endpoints=opts.author||author
 const {GITHUB_URL:git,USDT_TRC20:wallet,TG_GIFT_USER:user}=endpoints
 const telegram=/^[a-zA-Z0-9_]{5,32}$/.test(user||'')?'https://t.me/'+user:''
 const tron=/^T[1-9A-HJ-NP-Za-km-z]{33}$/.test(wallet||'')?wallet:''
 const shell=root.shadowRoot||root.attachShadow({mode:'open'})
 const style=document.createElement(opts.css?'style':'link')
 if(opts.css)style.textContent=opts.css
 else {style.rel='stylesheet';style.href=new URL('./social.css',import.meta.url).href}
 const host=document.createElement('div')
 host.className='wrap '+mode;host.lang=lang
 const dialog=document.createElement('dialog')
 dialog.setAttribute('aria-label',t.love)
 shell.replaceChildren(style,host,dialog)
 const button=(act,txt,icon,cls='')=>`<button type="button" class="${cls}" data-social="${act}">${icon?sicon(icon):''}${txt}</button>`
 const duel=`<div class="duel"><div class="motif" aria-hidden="true">${sicon('duel',134)}</div><div class="caption"><strong>${t.compare}</strong><p>${state.desc}</p></div><div class="group">${button('duel',t.invite,'duel','lime')}${button('rank',opts.showSubmit?({ru:'Добавить замер',en:'Post a score',es:'Enviar resultado'}[lang]):desktop?t.rank:t.ranklong,'trophy','quiet')}</div></div>`
 let suppressed=opts.demo?false:hidden()
 const draw=()=>{
  const dismiss=desktop?`<button data-social="dismiss" type="button" class="dismiss" aria-label="${t.hide}" title="${t.hide}">${sicon('close',16)}</button>`:''
  const tip=`<div class="tip">${snack(lang)}<div class="caption"><strong>${state.title||t.web}</strong><p>${t.small}</p></div>${button('tip',t.tip,'heart','gold')}${dismiss}</div>`
  if(mode==='links')host.innerHTML=`<div class="links">${button('site','upfps.com '+sicon('arrow',14),'globe','quiet')}${button('tip',t.love,'heart','side')}</div>`
  else if(mode==='foot')host.innerHTML=button('tip',t.love,'heart','quiet')
  else if(mode==='support')host.innerHTML=tip
  else host.innerHTML=duel+((!desktop||state.positive&&!suppressed)?tip:'')
  host.insertAdjacentHTML('beforeend','<div role="status" class="status"></div>')
 }
 function showTip(){
  const item=(act,icon,title,sub)=>`<button class="choice" type="button" data-social="${act}"><i>${sicon(icon,21)}</i><span><b>${title}</b><small>${sub}</small></span>${sicon(act==='friend'?'copy':'arrow',18)}</button>`
  dialog.innerHTML=`<div class="inside"><div class="top">${snack(lang)}<button class="exit" type="button" autofocus data-social="exit" aria-label="${t.close}">${sicon('close',20)}</button></div><h2>${t.thank}</h2><p>${t.lead}</p>
   <div class="list">${item('git','star',t.star,t.starsub)}${item('friend','copy',t.friend,t.link)}
   ${telegram?item('tg','gift',t.gift,t.giftsub+' @'+user):''}
   ${tron?`<details><summary><i>${sicon('coin',21)}</i><span><b>${t.usdt}</b><small>TRON · TRC20</small></span>${sicon('down')}</summary>
    <div class="wallet"><code dir="ltr">${tron}</code>${button('wallet',t.copy,'copy','gold')}<small>${t.network}</small></div></details>`:''}</div>
   <div role="status" class="status"></div><p class="fine">${t.free}</p></div>`
  dialog.showModal()
 }
 const status=s=>{(dialog.open?dialog:host).querySelector('.status').textContent=s}
 const openExternal=async url=>{
  if(opts.open)return opts.open(url)
  window.open(url,'_blank','noopener,noreferrer')
 }
 async function click(e){
  const k=e.target.closest('button[data-social]')?.dataset.social
  if(!k)return
  try{
   if(k==='tip')return showTip()
   if(k==='exit')return dialog.close()
   if(k==='dismiss'){suppressed=true;if(!opts.demo)keep(true);draw();host.querySelector('button')?.focus({preventScroll:true});return}
   if(k==='duel')return await opts.challenge()
   if(k==='rank'&&opts.showSubmit)return opts.showSubmit()
   if(k==='rank'||k==='site'){
    const url=localPage(lang,k==='rank'?'results/':'')
    if(opts.open)return await openExternal(url)
    return location.assign(new URL(url).pathname)
   }
   if(k==='git'&&git==='https://github.com/upfps/upfps')return await openExternal(git)
   if(k==='tg'&&telegram)return await openExternal(telegram)
   if(k==='friend'||(k==='wallet'&&tron)){
    const value=k==='friend'?localPage(lang):tron
    try{await navigator.clipboard.writeText(value);status(k==='friend'?t.done:t.copied)}
    catch{
     const s=dialog.querySelector('.status')
     s.textContent=t.manual+' '+value
     const range=document.createRange();range.selectNodeContents(s);range.setStart(s.firstChild,t.manual.length+1)
     const sel=window.getSelection();sel.removeAllRanges();sel.addRange(range)
    }
   }
  }catch{status(t.error)}
 }
 host.addEventListener('click',click);dialog.addEventListener('click',click)
 dialog.addEventListener('click',e=>{if(e.target===dialog)dialog.close()})
 draw()
 return ()=>{if(dialog.open)dialog.close();host.removeEventListener('click',click);shell.replaceChildren()}
}

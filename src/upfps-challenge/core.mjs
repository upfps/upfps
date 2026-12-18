// No network, identifiers or persistence. One link = one explicit snapshot.
export const MODES=['gain','low','fps']
export const MAX=6
export const ORIGIN='https://upfps.com/challenge/'
const encoder=new TextEncoder()
const decoder=new TextDecoder('utf-8',{fatal:true})
function check(ok,msg='invalid'){if(!ok)throw new Error(msg)}
function clean(value,bytes,alias=false){
 check(typeof value==='string')
 const s=value.normalize('NFC').trim().replace(/ +/g,' ')
 check(s&&encoder.encode(s).length<=bytes&&
   (alias?/^[\p{L}\p{N}_. -]{1,12}$/u:/^[\p{L}\p{N}\p{M} .():_+!&'’™®#/-]{1,42}$/u).test(s),alias?'alias':'game')
 return s
}
const integer=(n,max)=>{check(Number.isInteger(n)&&n>=1&&n<=max,'duration');return n}
export function normalizeGame(name){
 const s=clean(name,60)
 if(/^(cs ?2|counter[ -]strike 2|кс ?2)$/i.test(s))return 'CS2'
 // В русском интерфейсе программа пишет «Мир танков / World of Tanks», в таблице игроков — World of Tanks.
 if(/^(мир танков|world of tanks)( \/ world of tanks)?$/i.test(s))return 'World of Tanks'
 return s
}
export function player(p){
 const f=n=>{check(typeof n==='number'&&Number.isFinite(n)&&n>=0.01&&n<=9999,'numbers');return Math.round(n*100)/100}
 const before=f(p.before),after=f(p.after),lowBefore=f(p.lowBefore),lowAfter=f(p.lowAfter)
 check(lowBefore<=before&&lowAfter<=after,'lowError')
 return {alias:p.alias?clean(p.alias,24,true):'',before,after,lowBefore,lowAfter,app:p.app===true}
}
export function board({game,seconds,players,mode='gain',demo=false,lang='ru'}){
 check(MODES.includes(mode)&&['ru','en','es'].includes(lang))
 check(Array.isArray(players)&&players.length>0&&players.length<=MAX,'capacity')
 const rows=players.map(player)
 return {game:normalizeGame(game),seconds:integer(seconds,3600),mode,lang,demo:demo===true,players:rows}
}
export function change(b,a){
 const b100=Math.round(b*100),diff=Math.round(a*100)-b100
 if(Math.abs(diff)*100<3*b100)return 0
 return Math.sign(diff)*Math.round(Math.abs(diff)*1000/b100)/10
}
export function stats(raw){
 const p=player(raw)
 return {gain:change(p.before,p.after),low:change(p.lowBefore,p.lowAfter),fps:p.after}
}
export function ranking(input){
 const b=board(input)
 const rows=b.players.map((p,index)=>({...p,index,...stats(p)}))
 for(const row of rows){
   row.rank=1+rows.filter(x=>x[b.mode]>row[b.mode]).length
   row.tied=rows.some(x=>x.index!==row.index&&x[b.mode]===row[b.mode])
 }
 return rows.sort((a,c)=>a.rank-c.rank||a.index-c.index)
}
export function add(input,own){
 const b=board(input)
 check(normalizeGame(own.game).toLowerCase()===b.game.toLowerCase(),'otherGame')
 check(own.seconds===b.seconds,'otherTime')
 check(b.players.length<MAX,'capacity')
 const p=player(own)
 check(!b.players.some(x=>['before','after','lowBefore','lowAfter'].every(k=>x[k]===p[k])),'duplicate')
 return board({...b,players:[...b.players,p]})
}
export function fromBenchmarks(before,after,alias=''){
 check(before.gameKey&&before.gameKey===after.gameKey,'otherGame')
 const duration=s=>[30,60,120].find(x=>Math.abs(s-x)<=1)??Math.round(s)
 check(before.seconds>0&&after.seconds>0&&duration(before.seconds)===duration(after.seconds),'otherTime')
 return {game:normalizeGame(after.gameName),seconds:integer(duration(after.seconds),3600),
  ...player({before:before.avgFps,after:after.avgFps,lowBefore:before.low1Fps,lowAfter:after.low1Fps,app:true,alias})}
}
export function encode(input){
 const b=board(input),u=[]
 const write=(n,len)=>{for(let i=len-1;i>=0;i--)u.push((n>>>(8*i))&255)}
 function str(s){const bytes=encoder.encode(s);u.push(bytes.length,...bytes)}
 write(MODES.indexOf(b.mode)+(b.demo?4:0)+8*['ru','en','es'].indexOf(b.lang),1)
 write(b.seconds,2);str(b.game);write(b.players.length,1)
 for(const p of b.players){
   write(p.app?1:0,1);str(p.alias)
   for(const n of [p.before,p.after,p.lowBefore,p.lowAfter])write(Math.round(n*100),3)
 }
 return 'u1.'+btoa(String.fromCharCode(...u)).replaceAll('+','-').replaceAll('/','_').replace(/=+$/,'')
}
export const url=input=>ORIGIN+'#'+encode(input)
export function decode(value){
 check(typeof value==='string'&&value.length<=512)
 const key=value.trim().replace(/^https:\/\/upfps\.com\/challenge\/#/,'').replace(/^#/,'')
 check(/^u1\.[a-zA-Z0-9_-]{10,420}$/.test(key))
 const raw=atob(key.slice(3).replaceAll('-','+').replaceAll('_','/'))
 let pos=0
 function read(size){check(pos+size<=raw.length);let n=0;while(size--)n=n*256+raw.charCodeAt(pos++);return n}
 function str(){const n=read(1);return decoder.decode(Uint8Array.from({length:n},()=>read(1)))}
 const flags=read(1),seconds=read(2),game=str(),n=read(1),players=[]
 check(n>=1&&n<=MAX)
 for(let i=0;i<n;i++){
   const app=read(1)===1,alias=str(),get=()=>read(3)/100
   players.push({app,alias,before:get(),after:get(),lowBefore:get(),lowAfter:get()})
 }
 const b=board({game,seconds,players,lang:['ru','en','es'][flags>>3],mode:MODES[flags&3],demo:!!(flags&4)})
 check(pos===raw.length&&encode(b)===key)
 return b
}


import {player,normalizeGame,stats} from './core.mjs'
export const games='CS2,Fortnite,Valorant,Dota 2,Deadlock,Rust,War Thunder,GTA V,Minecraft,Forza Horizon 5,PUBG,Apex Legends,Call of Duty,GTA V Enhanced,GTA V (FiveM),Escape from Tarkov,League of Legends,Overwatch 2,Rainbow Six Siege,World of Tanks,S.T.A.L.K.E.R. 2,Dead by Daylight,Marvel Rivals,Elden Ring,Cyberpunk 2077,Helldivers 2,Genshin Impact,World of Warcraft,Path of Exile,Lost Ark,Roblox'.split(',')
export const hardware=['none','igpu','laptop','desktop']
export const equipment={ru:['Графика','Любая','Не указана','Встроенная','Ноутбук · дискретная','ПК · дискретная'],en:['Graphics','Any','Unspecified','Integrated','Laptop · dedicated','Desktop · dedicated'],es:['Gráficos','Todos','Sin especificar','Integrados','Portátil · dedicada','PC · dedicada']}
export const times=[30,60,120]
export const findGame=s=>games.find(g=>g.toLowerCase()===normalizeGame(s).toLowerCase())
export function entry(raw){
 const game=findGame(raw.game),seconds=raw.seconds
 if(!game||!times.includes(seconds))throw Error('category')
 const p=player({...raw,app:false})
 const review=raw.review??''
 if(typeof review!=='string'||review.length>240||/[<>@\p{Cc}\p{Cf}]|(?:www\.|https?:|(?:[\p{L}\d-]+\.)+[\p{L}]{2,}\b)|(?:\d[\s()+-]*){8}/iu.test(review+' '+p.alias))throw Error('content')
 const {alias,before,after,lowBefore,lowAfter}=p
 const gpu=raw.gpu??'none'
 if(!hardware.includes(gpu))throw Error('category')
 return {game,seconds,gpu,alias,before,after,lowBefore,lowAfter,review:review.trim().normalize('NFC'),...stats(p)}
}
export function leaderboard(rows,order='gain'){
 const m=['gain','low','fps'].includes(order)?order:'gain'
 const sorted=[...rows].sort((a,b)=>b[m]-a[m]||b.at-a.at)
 let rank=0
 const items=sorted.map((r,i)=>{
  if(i===0||sorted[i-1][m]!==r[m])rank=i+1
  return {...r,rank}
 })
 const n=items.length,half=Math.floor(n/2)
 const median=n?Math.round((sorted[half][m]+sorted[n-1-half][m])*50)/100:null
 return {count:n,median,top:sorted[0]?.[m]??null,items:items.slice(0,50)}
}

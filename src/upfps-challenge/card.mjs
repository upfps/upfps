import qr from './qr.mjs'
import {board,ranking,url,MAX} from './core.mjs'
import {lineForGame} from './hooks.mjs'
import {dict} from './i18n.mjs'
import {achievements,scenery,league,leagues,rewardText,theme} from './themes.mjs'
export const formats={wide:[1200,675],feed:[1080,1350],story:[1080,1920]}
export function label(x){
 if(x.gain*x.low<0)return 'mix'
 if(x.gain<0||x.low<0)return 'down'
 if(x.gain>=10&&x.low>=10)return 'double'
 if(x.gain>=20)return 'boost'
 if(x.low>=3&&x.low>x.gain)return 'smooth'
 if(x.gain>=3)return 'up'
 return 'steady'
}
export function pct(v,lang='ru'){
 const s=(v>0?'+':v<0?'−':'≈')+Math.abs(v)+'%'
 return lang==='ru'?s.replace('.',','):s
}
export function describe(raw){
 const b=board(raw),t=dict[b.lang],n=b.players.length,rows=ranking(b),x=rows.find(p=>p.index===n-1),badge=label(x)
 const fmt=v=>String(v).replace('.',b.lang==='ru'?',':'.')
 const value=p=>b.mode==='fps'?fmt(p.fps)+' FPS':pct(p[b.mode],b.lang)
 const name=p=>p.alias||t.player+' '+(p.index+1)
 const rank=n===1?'':(x.tied?t.tied:t.group)+' #'+x.rank+'/'+n
 const generic=n===MAX?t.fullText:badge==='mix'?t.cbMixed:b.mode!=='fps'&&x[b.mode]<0?t.cbDown:b.mode!=='fps'&&!x[b.mode]?t.cbFlat:n>1?x.rank===1&&!x.tied?t.cbWin:t.cbChase:b.mode==='gain'?t.cbGain:b.mode==='low'?t.cbLow:t.cbFps
 const hook=lineForGame(theme(b.game)[0],b,x,generic)
 const link=url(b)
 const awards=achievements(x,t,b.lang,b.seconds,badge)
 const award=awards.includes(raw.award)?raw.award:awards[0]
 const division=rewardText(b.lang)[3]+' '+leagues[league(x)]+' FPS'
 const caption=[(b.demo?'['+t.example+'] ':'')+b.game+' · '+t[b.mode]+' '+value(x)+(rank?' · '+rank:''),award+' · '+division,
 t.avg+' '+fmt(x.before)+' → '+fmt(x.after)+'  /  1% low '+fmt(x.lowBefore)+' → '+fmt(x.lowAfter)+' · 2 × '+b.seconds+' '+t.sec,
 hook+' #UpFPS'].join('\n')
 return {b,t,x,n,rows,badge,awards,award,division,fmt,value,name,rank,hook,link,caption,text:caption+'\n'+link}
}
export const palette={green:'#B8F34A',white:'#F4F6F9',gray:'#abb4c1',amber:'#FFB547',red:'#FF7979'}
export function draw(canvas,raw,format='wide'){
 const {b,t,x,n,award,division,fmt,value,name,hook,link}=describe(raw)
 const [W,H]=formats[format],wide=format==='wide',story=format==='story'
 canvas.width=W;canvas.height=H
 const c=canvas.getContext('2d')
 const {white,gray,amber,red}=palette
 const [style,green]=theme(b.game)
 const performance=b.mode==='fps'?1:x[b.mode]
 const color=performance<0?red:performance>0?green:amber
 const offset=story?254:0
 const ys=v=>v+offset
 function box(x,y,w,h,fill,r=0,line=null){
  c.beginPath();c.roundRect(x,y,w,h,r);c.fillStyle=fill;c.fill()
  if(line){c.lineWidth=2;c.strokeStyle=line;c.stroke()}
 }
 const ink=(str,x,y,size,fill=white,max=1000,kind='body',align='left')=>{
  c.save()
  const font=kind==='head'?'800 '+size+'px "Unbounded","UnboundedCyr",Arial,sans-serif':kind==='mono'?'600 '+size+'px "JetBrains Mono","JetBrains MonoCyr",monospace':(kind==='thin'?'400 ':'700 ')+size+'px "Inter","InterCyr",Arial,sans-serif'
  c.font=font;c.fillStyle=fill;c.textAlign=align;c.textBaseline='alphabetic'
  c.fillText(String(str).replaceAll('≈','~').replaceAll('−','-'),x,y,max);c.restore()
 }
 function polygon(coords,fill,line,width=2){
  c.beginPath();coords.forEach(([a,b],i)=>i?c.lineTo(a,b):c.moveTo(a,b));c.closePath()
  if(fill){c.fillStyle=fill;c.fill()}
  if(line){c.strokeStyle=line;c.lineWidth=width;c.stroke()}
 }
 function bolt(x,y,size,fill){
  c.save();c.translate(x,y);c.scale(size/24,size/24)
  polygon([[13,2],[4,14],[11,14],[10,22],[19,10],[12,10]],fill);c.restore()
 }
 function crown(cx,cy,s,accent){
  c.save();c.translate(cx,cy);c.scale(s,s)
  if(['pulse','sky','ember'].includes(style))for(const d of [1,-1]){
   c.save();c.scale(d,1)
   for(let i=0;i<3;i++){
    let yy=-52+i*33
    polygon([[72,yy],[172-20*i,yy-25],[148-20*i,yy+3],[72,yy+23]],i===0?accent:i===1?accent+'a0':accent+'66')
   }
   c.restore()
  }
  const pts=style==='blocks'?[[-82,-83],[82,-83],[82,61],[58,61],[58,81],[30,81],[30,97],[-30,97],[-30,81],[-58,81],[-58,61],[-82,61]]:style==='dust'||style==='city'?Array.from({length:60},(_,i)=>[Math.cos(i*Math.PI/30)*86,Math.sin(i*Math.PI/30)*86]):style==='angles'||style==='race'?[[-67,-76],[112,-76],[66,79],[-112,79]]:[[0,-101],[98,-62],[83,41],[0,102],[-83,41],[-98,-62]]
  polygon(pts,'#11161b',accent,5)
  c.save();c.scale(.87,.87)
  const g=c.createLinearGradient(-90,-100,72,82)
  g.addColorStop(0,green+'77');g.addColorStop(.4,green+'22');g.addColorStop(1,'#101415')
  polygon(pts,g,green+'77',2);c.restore()
  if(n>1){
   ink('#'+x.rank,0,20,78,accent,130,'head','center')
   ink('/ '+n,0,56,24,white,92,'mono','center')
  }else bolt(-64,-65,128,accent)
  c.restore()
 }
 function qrCode(x,y,space){
  const grid=qr.create(link,{errorCorrectionLevel:'M'}).modules
  const side=grid.size+8,k=Math.floor(space/side)
  const pad=Math.floor((space-grid.size*k)/2)
  box(x,y,space,space,'#fff',10)
  c.fillStyle='#080a0b'
  for(let r=0;r<grid.size;r++)for(let col=0;col<grid.size;col++)if(grid.get(r,col))c.fillRect(x+pad+col*k,y+pad+r*k,k,k)
 }
 box(0,0,W,H,'#0e1013')
 scenery(c,b.game,W,H,ys(wide?219:365),wide)
 const pad=wide?49:62,top=ys(wide?35:58),mark=wide?45:59
 box(pad,top,mark,mark,green,mark*.23);bolt(pad+mark*.07,top+mark*.065,mark*.87,'#0e1013')
 ink('UpFPS',pad+mark+12,top+mark*.8,wide?33:43,white,250,'head')
 const origin=(b.demo?t.example+'  /  ':'')+(x.app?t.app:t.manual)
 ink(origin.toUpperCase(),W-pad,top+mark*.73,wide?19:24,b.demo?amber:gray,wide?570:605,'mono','right')
 box(pad,top+mark+(wide?19:33),W-2*pad,2,'#30363a')
 const nameLine=b.game+'    /    '+name(x)
 ink(nameLine,pad,ys(wide?142:216),wide?29:40,white,wide?683:943,'head')
 ink(t[b.mode].toUpperCase(),pad,ys(wide?193:298),wide?22:29,gray,wide?640:595,'mono')
 const points=b.mode==='fps'?fmt(x.fps):value(x)
 ink(points,pad-5,ys(wide?320:454),wide?139:162,color,wide?643:568,'head')
 const badgeStr=b.mode==='fps'?'FPS   /   '+award:award
 ink(badgeStr.toUpperCase(),pad,ys(wide?365:520),wide?24:29,white,wide?596:580,'mono')
 const rankX=wide?927:835
 crown(rankX,ys(wide?219:365),wide?.93:1.04,n>1&&x.rank>1?'#dce4ef':green)
 ink((n===1?t.single:x.tied?t.tied:t.group).toUpperCase(),rankX,ys(wide?353:518),wide?21:24,white,wide?350:365,'head','center')
 function metric(left,y,w,h,label,pre,post,delta){
  box(left,y,w,h,'#171b20',18,'#333b40')
  const k=wide?1:1.21
  ink(label,left+22,y+35*k,20*k,gray,w*.57,'body')
  ink(pct(delta,b.lang),left+w-21,y+35*k,21*k,delta>0?green:delta<0?red:amber,w*.35,'mono','right')
  const span=w-44,l=(span-30)/2
  for(const [i,v] of [pre,post].entries()){
   let p=left+22+(l+30)*i
   ink((i?t.post:t.pre).toUpperCase(),p,y+68*k,16*k,gray,l-6,'mono')
   ink(fmt(v),p,y+111*k,42*k,i?white:'#c5ceda',l-5,'mono')
   box(p,y+h-22,l,7,'#30363e',3);box(p,y+h-22,l*v/Math.max(pre,post),7,i?green:'#8996a9',3)
  }
 }
 const y=ys(wide?394:568),cardW=wide?425:465
 metric(pad,y,cardW,wide?145:190,t.avg,x.before,x.after,x.gain)
 metric(pad+cardW+(wide?22:26),y,cardW,wide?145:190,'1% low',x.lowBefore,x.lowAfter,x.low)
 const info='2 × '+b.seconds+' '+t.sec+'   /   '+t.unverified+'   /   '+division
 if(wide){
  ink(info,pad,579,18,gray,865,'mono')
  ink(hook,pad,633,31,white,850,'head')
  qrCode(956,393,196)
  ink('upfps.com',1054,631,25,green,195,'head','center')
 }else{
  ink(info,pad,ys(814),25,gray,W-2*pad,'mono')
  const words=hook.split(' ')
  let lines=['']
  c.font='800 52px "Unbounded",sans-serif'
  for(let word of words){
   const next=(lines.at(-1)+' '+word).trim()
   if(c.measureText(next).width>935&&lines.at(-1)&&lines.length<2)lines.push(word)
   else lines[lines.length-1]=next
  }
  lines.forEach((s,i)=>ink(s,pad,ys(910+i*68),52,white,948,'head'))
  box(pad,ys(1021),950,2,'#3c4347')
  ink((n===MAX?t.full:t.answer).toUpperCase(),pad,ys(1104),35,green,650,'head')
  ink(t.scan,pad,ys(1156),30,gray,640,'body')
  ink('upfps.com',pad,ys(1243),50,white,615,'head')
  qrCode(768,ys(1048),244)
  if(story){
   for(let i=-1;i<2;i++){
    const shift=i<0?-470:1450
    if(i===0)continue
    for(let n=0;n<6;n++)polygon([[0,shift+20*n],[1080,shift+20*n+370],[1080,shift+20*n+380],[0,shift+20*n+10]],green+'18')
   }
  }
 }
 return canvas
}


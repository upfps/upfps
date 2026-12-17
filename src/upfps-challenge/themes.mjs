// Original vector scenery. No game logos, screenshots, telemetry or network requests.
export const leagues=['<60','60–119','120–179','180+']
export const league=p=>p.before<60?0:p.before<120?1:p.before<180?2:3
const rewards={
 ru:['Ровный кадр','Второе дыхание','Взял планку','Старт','Лига','Выбрать достижение','По FPS до настройки','Все лиги','Тест на выносливость'],
 en:['Steady frames','Second wind','Milestone','Starting FPS','League','Pick an achievement','By initial FPS','All leagues','Endurance test'],
 es:['Cuadros estables','Segundo impulso','Meta superada','FPS iniciales','Liga','Elige un logro','Por FPS iniciales','Todas las ligas','Prueba de resistencia']
}
export const rewardText=l=>rewards[l]
export function achievements(p,t,l,seconds,badge){
 const a=rewards[l],out=[]
 if(p.gain>=0&&p.low>=0){
  if(p.gain>0)for(const h of [360,240,180,165,144,120,90,75,60,45,30])if(p.before<h&&p.after>=h){out.push(a[2]+' · '+h+' FPS');break}
  if(p.low>0&&p.low>=p.gain)out.push(t.smooth)
  if(p.lowAfter>=p.after*.85)out.push(a[0])
  if(p.before<60&&p.gain>=10)out.push(a[1])
  if(p.low>=10&&p.gain>=10)out.push(t.double)
  if(p.gain>=20)out.push(t.boost)
 }
 out.push(t[badge])
 if(seconds>=120)out.push(a[8]+' · 120'+(seconds>120?'+':'')+' '+t.sec)
 return [...new Set(out)]
}
export function theme(game){
 const g=game.toLowerCase(),is=re=>re.test(g)
 if(is(/cs ?2|counter.strike/))return ['dust','#ffbd5b','#9b5729','#291e1a']
 if(is(/minecraft|roblox/))return ['blocks','#91f97c','#29979d','#14293c']
 if(is(/valorant|overwatch/))return ['angles','#ff7985','#d62751','#270f29']
 if(is(/fortnite|genshin/))return ['isles','#63edff','#8751df','#211551']
 if(is(/war thunder|tanks|flight/))return ['sky','#84e0ff','#4677a4','#0f2637']
 if(is(/dota|diablo|elden|league of legends|warcraft|lost ark|exile/))return ['ember','#ffaf69','#b43220','#280f1b']
 if(is(/forza|racing|rally|speed|f1\b|assetto|gran turismo/))return ['race','#e6ff47','#719516','#102622']
 if(is(/gta|grand theft|cyberpunk/))return ['city','#ff8bd6','#a4379f','#211747']
 if(is(/rust|tarkov|pubg|dead by|s\.t\.a|call of duty|siege/))return ['rust','#ff9f61','#ab5137','#271b1c']
 return ['pulse','#bbf855','#537741','#111e21']
}
export function scenery(c,game,W,H,Y,wide){
 const [style,accent,mid,base]=theme(game)
 const rect=(x,y,w,h,t)=>{c.fillStyle=t;c.fillRect(x,y,w,h)}
 const circle=(x,y,r,t)=>{c.fillStyle=t;c.beginPath();c.arc(x,y,r,0,Math.PI*2);c.fill()}
 const stroke=(x,y,r,t,w=2)=>{c.strokeStyle=t;c.lineWidth=w;c.beginPath();c.arc(x,y,r,0,Math.PI*2);c.stroke()}
 const poly=(t,...p)=>{c.fillStyle=t;c.beginPath();for(let i=0;i<p.length;i+=2)c.lineTo(p[i],p[i+1]);c.closePath();c.fill()}
 const line=(t,w,...p)=>{c.strokeStyle=t;c.lineWidth=w;c.beginPath();for(let i=0;i<p.length;i+=2)c.lineTo(p[i],p[i+1]);c.stroke()}
 const bg=c.createLinearGradient(0,0,W,H*.2)
 bg.addColorStop(0,'#090d13');bg.addColorStop(1,base);rect(0,0,W,H,bg)
 c.save()
 c.translate(wide?927:835,Y);if(!wide)c.scale(1.12,1.12)
 const glow=c.createRadialGradient(0,0,0,0,0,430)
 glow.addColorStop(0,mid);glow.addColorStop(.5,mid+'a0');glow.addColorStop(1,base+'00')
 rect(-500,-500,1000,1000,glow)
 const dark='#0c1019',deep='#161b29'
 let seed=594
 const random=()=>{seed=(seed*16807)%2147483647;return seed/2147483647}
 if(style==='dust'){
  circle(52,-8,129,'#ffc26599')
  for(let i=0;i<8;i++){
   const x=-340+95*i,y=16-random()*94
   rect(x,y,105,155,base);rect(x-3,y-3,106,7,dark)
   for(let j=0;j<4;j++)rect(x+13+j*20,y+18,11,15,dark)
  }
  for(const x of [-176,158]){
   rect(x-12,-77,24,183,dark);rect(x-18,-89,36,16,dark)
   rect(x-10,-110,20,20,dark);circle(x,-109,10,dark);rect(x-1,-137,2,24,dark)
  }
  line(dark,2,-300,-114,-175,-60,-120,-50,0,-36,125,-42,215,-95,300,-145)
  for(const r of [71,98,106])stroke(0,-4,r,accent+'99',r===98?1:3)
  for(let i=0;i<4;i++){rect(88,-5,37,3,accent);c.rotate(Math.PI/2)}
 }else if(style==='blocks'){
  rect(57,-111,56,56,'#ffecab')
  for(let i=0;i<9;i++)rect(random()*570-330,-random()*160-42,random()*90+40,13,'#cfffff52')
  for(let j=0;j<2;j++)for(let i=-16;i<14;i++){
   const y=(Math.floor(3*Math.sin(i/3+j*4)+random()*1.8)+j*3)*20
   rect(i*24,y,25,270,j?'#20372c':'#17505a');rect(i*24,y,25,9,j?'#86cc51':'#52bc96')
   if(j===1)for(let k=0;k<5;k++)rect(i*24+~~(random()*4)*5,y+14+~~(random()*9)*6,6,6,'#ad8d6044')
  }
  for(const x of [-199,-148,137,198]){
   const y=x===137?-78:-35
   rect(x-6,y,13,170,'#4e3426')
   for(let k=0;k<4;k++){rect(x-13-k*7,y-42+k*19,26+k*14,22,'#1c543a');rect(x-13-k*7,y-42+k*19,9+k*9,8,'#48a057')}
  }
 }else if(style==='city'||style==='race'){
  for(let i=0;i<15;i++){
   const y=i*13-100,half=Math.sqrt(Math.max(0,112**2-y**2))
   rect(-half,y,half*2,13-i*.67,i<6?'#ffbf6b':accent)
  }
  for(let i=-11;i<10;i++){
   const h=35+random()*110
   rect(i*31,95-h,30,200,deep)
   for(let j=0;j<5;j++)rect(i*31+4,100-h+j*12,18,3,j%2?'#ffbf6b66':'#ff9bde66')
  }
  if(style==='city')for(const [x,yy] of [[-176,-58],[153,-92],[212,-52]]){
   line(dark,9,x+16,160,x,yy+40,x,yy)
   for(let j=-3;j<=3;j++)poly(dark,x,yy,x+20*j,yy-44+Math.abs(j)*8,x+28*j,yy-6+Math.abs(j)*5,x+18*j,yy-22+Math.abs(j)*6)
  }
  else{
   poly(dark,-330,160,-20,-10,20,-10,320,160)
   for(const d of [-1,1])line(accent,6,d*31,0,d*241,151)
   for(let i=0;i<14;i++)for(let j=0;j<4;j++)if((i+j)%2)rect(-275+i*28,-130+j*28,28,28,'#ffffff27')
  }
 }else if(style==='angles'){
  for(let i=0;i<18;i++){
   const x=random()*700-330,y=random()*380-180
   poly(i%3?'#ff456873':'#ffd9eb52',x,y,x+random()*141+15,y,x-125,y+174)
  }
  poly('#ff425d',-304,104,-49,-153,-95,-50,-193,77)
  poly('#4ffbdc',42,99,237,-110,184,-16,116,68)
  line('#ffe4ed',3,-207,44,-112,-55,-64,-55,34,-142)
 }else if(style==='isles'){
  for(let i=0;i<84;i++)circle(random()*660-330,random()*310-190,random()*2,'#efeaff')
  stroke(17,-4,145,'#d689ff',4);stroke(17,-4,134,'#9b95ff',1)
  for(const [x,y,s] of [[-192,-43,1],[142,15,1.1],[95,-80,.52],[-124,58,.65]]){
   c.save();c.translate(x,y);c.scale(s,s)
   poly('#272059',-51,0,47,-8,31,27,6,55,-16,21)
   poly('#7e45b0',3,-5,47,-8,31,27,6,55);poly('#5debba',-53,-1,-21,-14,46,-8,6,8)
   for(let i=-1;i<2;i++)poly('#165553',i*19-10,-9,i*19,-45+Math.abs(i)*16,i*19+8,-10)
   c.restore()
  }
 }else if(style==='rust'){
  circle(-102,-19,101,'#ffa45e88')
  for(let i=0;i<19;i++){const x=i*34-350,y=random()*102-21;rect(x,y,36,180,dark);rect(x+8,y-42,6,50,dark)}
  for(const x of [-174,141]){
   for(const d of [-1,1])line(deep,6,x+d*41,118,x+d*4,-107)
   for(let i=0;i<7;i++){const y=i*29-88;line(deep,3,x-10-i*5,y,x+10+i*5,y+27,x-10-i*5,y+27,x+10+i*5,y)}
   for(let i=0;i<3;i++)rect(x-40,-79+i*23,80,5,deep)
  }
 }else if(style==='sky'){
  for(let i=0;i<35;i++)circle(random()*750-390,65+random()*105,24+random()*70,'#9ac9ed2b')
  for(const [x,y,s] of [[-138,-73,1],[139,-27,.82],[-201,4,.51]]){
   c.save();c.translate(x,y);c.rotate(-.43);c.scale(s,s)
   for(const f of [-1,1]){
    line('#d9fcff59',2,0,f*8,-420,f*12)
    poly(dark,63,0,26,f*7,4,f*8,-15,f*51,-27,f*53,-15,f*9,-45,f*5,-58,f*22,-64,f*20,-58,0)
   }
   c.restore()
  }
 }else if(style==='ember'){
  for(let i=0;i<100;i++){const x=random()*640-320,y=random()*360-188;line(i%2?accent:'#fa4c28',random()*3,x,y,x+4,y-8)}
  for(let i=0;i<30;i++){
   const x=random()*660-330,y=120-random()*210
   poly(dark,x-72,155,x,y,x+41,155);poly('#803431',x,y,x+10,155,x+41,155)
   line('#ffa26495',2,x,y,x-20,y+69)
  }
 }else{
  for(let i=0;i<18;i++)line(accent+'18',16,i*51-315,-310,i*51-645,330)
  line(accent,4,-286,19,-209,19,-181,-24,-153,63,-128,-18,-73,-18,67,48,122,48,169,-80,185,10,296,10)
 }
 c.restore()
 const veil=c.createLinearGradient(0,0,W,0)
 veil.addColorStop(0,'#0b0e15');veil.addColorStop(.43,'#0b0e15f7');veil.addColorStop(.7,'#0b0e1500')
 rect(0,0,W,H,veil)
 const shade=c.createLinearGradient(0,Y-185,0,Y+176)
 shade.addColorStop(0,'#080c14fa');shade.addColorStop(.18,'#080c1444');shade.addColorStop(.53,'#080c1400');shade.addColorStop(.91,'#090c12fa')
 rect(0,0,W,H,shade)
 return accent
}

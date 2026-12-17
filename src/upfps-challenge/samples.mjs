export function sample(key='demoWin',lang='ru'){
 const players=[['Sova',112,129,67,79],['Rift',141,169,77,85],['Kira',88,103,63,69],['VOLT',120,162,69,92]]
 if(key==='demoFlat')players[3]=['VOLT',120,122,69,70]
 if(key==='demoMixed')players[3]=['VOLT',120,147,69,57]
 if(key==='demoLoss')players[3]=['VOLT',120,108,69,62]
 return {lang,mode:'gain',game:'CS2',seconds:60,demo:true,players:(key==='demoSolo'?players.slice(-1):players).map(([alias,before,after,lowBefore,lowAfter])=>({alias,before,after,lowBefore,lowAfter,app:false}))}
}

// Provided numbers and position always take precedence over game flavour.
const taunts={
 blocks:['Даже на этом железе. Побьёшь?','Even on this rig. Can you beat it?','Hasta con esta PC. ¿Lo superas?'],
 angles:['Теперь твой ход. Какой 1% low?','Your turn. What’s your 1% low?','Tu turno. ¿Cuál es tu 1% low?'],
 city:['Та же улица. Сколько у тебя?','Same street. What’s your FPS?','Misma calle. ¿Cuántos FPS te da?'],
 race:['Мой заезд готов. Твоя очередь.','That’s my lap. Your turn.','Ya hice mi vuelta. Te toca.'],
 rust:['Сколько вытянешь у своей базы?','How many FPS at your base?','¿Cuántos FPS logras en tu base?'],
 isles:['Где приземлимся для реванша?','Where do we drop for round two?','¿Dónde caemos para la revancha?'],
 sky:['Беру высоту. Догонишь?','Climbing. Can you catch me?','Voy subiendo. ¿Me alcanzas?'],
 ember:['Проверим в замесе?','Can you match it in a team fight?','¿Lo probamos en plena pelea?']
}
export function lineForGame(style,b,x,original){
 if(b.players.length===6||x.gain<0||x.low<0||!x[b.mode]||x.tied)return original
 if(style==='angles'&&b.mode!=='low')return original
 return taunts[style]?.[['ru','en','es'].indexOf(b.lang)]||original
}

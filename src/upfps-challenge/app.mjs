import {openDialog} from './ui.mjs'
import {fromBenchmarks} from './core.mjs'
import {findGame} from './results-core.mjs'
import {dict} from './i18n.mjs'
const words=lang=>dict[lang.slice(0,2)]||dict.en
export const buttonTitle=lang=>words(lang).action
// extra — дополнительные настройки окна (например, publish: своя отправка в рейтинг вместо перехода на сайт).
export function launch(before,after,lang,bridge,extra={}){
 const t=words(lang)
 try{return openDialog({...extra,run:fromBenchmarks(before,after),lang,bridge})}
 catch(e){throw Error(t[e.message]||t.numbers)}
}
// Замер для рейтинга игроков: игра из списка таблицы и длительность 30/60/120 с, иначе ошибка 'category'.
export function leaderboardRun(before,after){
 const r=fromBenchmarks(before,after),game=findGame(r.game)
 if(!game||![30,60,120].includes(r.seconds))throw Error('category')
 return {game,seconds:r.seconds,before:r.before,after:r.after,lowBefore:r.lowBefore,lowAfter:r.lowAfter}
}

import {openDialog} from './ui.mjs'
import {fromBenchmarks} from './core.mjs'
import {dict} from './i18n.mjs'
const words=lang=>dict[lang.slice(0,2)]||dict.en
export const buttonTitle=lang=>words(lang).action
export function launch(before,after,lang,bridge){
 const t=words(lang)
 try{return openDialog({run:fromBenchmarks(before,after),lang,bridge})}
 catch(e){throw Error(t[e.message]||t.numbers)}
}

import type {Bench} from './app.mjs'
interface PublicConfig {GITHUB_URL:string;TG_GIFT_USER:string;SHARE_URL:string;USDT_TRC20:string}
interface Props {mode:'links'|'desktop';lang:string;author:PublicConfig;open:(url:string)=>Promise<void>;challenge?:()=>void;showSubmit?:()=>void;run?:{before:number;after:number;lowBefore:number;lowAfter:number}}
export function mountSocial(root:HTMLElement,options:Props):()=>void
export function localPage(lang:string,path?:string):string

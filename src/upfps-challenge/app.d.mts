export interface Bench {gameKey:string;gameName:string;seconds:number;avgFps:number;low1Fps:number}
interface Bridge {save:(bytes:Uint8Array,name:string)=>Promise<void>;copy:(bytes:Uint8Array)=>Promise<void>;copyText?:(text:string)=>Promise<void>;open:(url:string)=>Promise<void>}
export function buttonTitle(lang:string):string
export function launch(before:Bench,after:Bench,lang:string,bridge:Bridge):()=>void

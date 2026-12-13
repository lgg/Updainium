import type {DownloadProgress} from "./downloadFlow.ts";
export function transferPercent(progress:DownloadProgress|null|undefined):number|null{
 if(!progress||!["downloading","paused"].includes(progress.phase)||progress.total===null||!Number.isSafeInteger(progress.total)||progress.total<=0||!Number.isSafeInteger(progress.received)||progress.received<0||progress.received>progress.total)return null;
 return progress.received===progress.total?100:Math.min(99,Math.floor(progress.received/progress.total*100));
}
export function transferFor(id:string|null|undefined,progress:DownloadProgress|null|undefined):DownloadProgress|null{
 return id&&progress?.downloadId===id?progress:null;
}

import type {DownloadProgress,DownloadStatus} from "./downloadFlow.ts";
export type CenterControl="pause"|"resume"|"cancel"|"pause-queue"|"resume-queue"|"cancel-queue";
export type CenterActive={
 id:string|null; name:string; progress:DownloadProgress|null; status:DownloadStatus;
 queue?:{done:number;total:number;paused:boolean};
 controls:CenterControl[]; control:(action:CenterControl)=>Promise<void>|void;
};
let current=$state<CenterActive|null>(null);
let owner:symbol|undefined;
export function publishCenter(key:symbol,value:CenterActive|null){owner=key;current=value;}
export function clearCenter(key:symbol){if(owner===key){owner=undefined;current=null;}}
export function getCenter(){return current;}

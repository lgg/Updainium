import {SnackbarQueue,type SnackbarKind,type Notice} from "./snackbarQueue.ts";
export type {SnackbarKind};
const queue=new SnackbarQueue();
export const snackbar = $state({open:false,message:"",kind:"info" as SnackbarKind,id:0,pendingErrors:0,overflow:0});
let timer:ReturnType<typeof setTimeout>|undefined;
let hovered=false,focused=false;
let visible:Notice|undefined;
function stop(){if(timer!==undefined)clearTimeout(timer);timer=undefined;}
function arm(){
  stop();
  if(visible?.kind==="info"&&!hovered&&!focused){
    const reviewed=visible;
    timer=setTimeout(()=>{if(visible===reviewed&&!hovered&&!focused)hideSnackbar();},reviewed.timeout);
  }
}
function publish(){
  snackbar.pendingErrors=queue.pendingErrors;snackbar.overflow=queue.overflow;
  if(visible===queue.current)return;
  visible=queue.current;snackbar.id++;
  snackbar.open=Boolean(visible);snackbar.message=visible?.message??"";snackbar.kind=visible?.kind??"info";
  arm();
}
export function showSnackbar(message:string,timeout=5000,kind:SnackbarKind="info"){
  queue.push({message,kind,timeout:Number.isFinite(timeout)?Math.max(1000,timeout):5000},hovered||focused);publish();
}
export function setSnackbarInteraction(part:"hover"|"focus",value:boolean){
  if(part==="hover")hovered=value;else focused=value;
  if(hovered||focused){stop();return;}
  queue.release();publish();arm();
}
export function hideSnackbar(){
  queue.dismiss();
  if(!queue.current&&queue.overflow){
    const count=queue.overflow;queue.clearOverflow();
    queue.push({message:`${count} additional error notifications exceeded the review queue. Check operation history and logs before retrying.`,kind:"error",timeout:0},false);
  }
  if(!queue.current){hovered=false;focused=false;}
  publish();
}

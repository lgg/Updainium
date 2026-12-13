export type StartupStage="settings"|"appearance"|"keymap"|"library";
export function createStartupReadiness(){
  const stages=new Set<StartupStage>();
  const listeners=new Set<()=>void>();
  const ready=()=>stages.size===4;
  function mark(stage:StartupStage){
    if(ready())return;
    stages.add(stage);
    if(ready())for(const listener of [...listeners])if(listeners.has(listener))listener();
  }
  function onReady(listener:()=>void){
    if(ready()){listener();return ()=>{};}
    listeners.add(listener);return ()=>{listeners.delete(listener);};
  }
  return {mark,onReady,ready};
}
export const startupReadiness=createStartupReadiness();

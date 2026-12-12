export type ExitBlocker="draft"|"busy"|"settings"|"timeout";
type Participant={check:()=>ExitBlocker|undefined;flush?:()=>Promise<void>};
export function createGuiShutdown(){
  let owner:string|undefined;
  const participants=new Set<Participant>();
  const activities=new Set<symbol>();
  function acquire(){
    if(owner!==undefined)return undefined;
    const token=Symbol("gui-activity");activities.add(token);
    return ()=>{activities.delete(token);};
  }
  async function track<T>(operation:()=>Promise<T>|T):Promise<T>{
    const release=acquire();
    if(!release)throw Error("Application shutdown is pending.");
    try{return await operation();}finally{release();}
  }
  function begin(id:string){
    if(owner!==undefined)return false;
    owner=id;return true;
  }
  function finish(id:string){if(owner===id)owner=undefined;}
  function register(participant:Participant){
    participants.add(participant);return ()=>{participants.delete(participant);};
  }
  function check(){
    const reasons=[...participants].map(p=>{try{return p.check();}catch{return "settings" as const;}});
    return reasons.includes("draft")?"draft":reasons.includes("settings")?"settings":activities.size?"busy":reasons.find(reason=>reason!==undefined);
  }
  async function prepare(id:string,flush:()=>Promise<void>,now=()=>performance.now(),sleep=(ms:number)=>new Promise<void>(resolve=>setTimeout(resolve,ms))):Promise<ExitBlocker|undefined>{
    const deadline=now()+8000;
    while(owner===id&&now()<deadline){
      const reason=check();
      if(reason==="draft"||reason==="settings")return reason;
      if(reason){await sleep(100);continue;}
      const reviewed=[...participants];
      try{
        for(const participant of reviewed){
          if(owner!==id||now()>=deadline)return "timeout";
          if(participants.has(participant))await participant.flush?.();
        }
        if(owner!==id||now()>=deadline)return "timeout";
        await flush();
      }catch{return "settings";}
      if(owner!==id||now()>=deadline)return "timeout";
      if(reviewed.length!==participants.size||reviewed.some(p=>!participants.has(p)))continue;
      const after=check();
      if(!after)return undefined;
      if(after==="draft"||after==="settings")return after;
      await sleep(100);
    }
    return "timeout";
  }
  return {begin,finish,register,prepare,acquire,track,blocker:check,pending:()=>owner!==undefined};
}
export const guiShutdown=createGuiShutdown();

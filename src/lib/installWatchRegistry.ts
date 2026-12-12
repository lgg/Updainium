type Job={key:string;cancelled:boolean;run:(cancelled:()=>boolean)=>Promise<void>};

/** Retain ownership until the original bounded observation settles.
 * Cancellation never admits a second worker for the same source early. */
export function createInstallWatchRegistry(limit:number,onError:(error:unknown)=>void){
  if(!Number.isInteger(limit)||limit<1)throw Error("Invalid installer watch limit");
  const active=new Map<string,Job>(),queued=new Map<string,Job>();
  function pump(){
    while(active.size<limit){
      const next=[...queued].find(([id])=>!active.has(id));
      if(!next)return;
      const [id,job]=next;queued.delete(id);active.set(id,job);
      void Promise.resolve().then(()=>job.run(()=>job.cancelled)).catch(onError).finally(()=>{
        if(active.get(id)===job)active.delete(id);
        pump();
      });
    }
  }
  function submit(id:string,key:string,run:Job["run"]){
    const previous=active.get(id);
    if(queued.get(id)?.key===key||previous?.key===key&&!previous.cancelled)return;
    if(previous)previous.cancelled=true;
    queued.set(id,{key,cancelled:false,run});pump();
  }
  function cancel(id:string){
    queued.delete(id);const job=active.get(id);if(job)job.cancelled=true;
  }
  function stop(){
    queued.clear();for(const job of active.values())job.cancelled=true;
  }
  return {submit,cancel,stop};
}

/** A restart does not renew the original ten-minute polling budget.
 * An older bound attempt may receive one independently bounded readback. */
export function installWatchWindow(at:number,now:number,recovering:boolean,bound:boolean):{mode:"poll"|"readback";deadline:number}|undefined{
  if(!Number.isSafeInteger(at)||at<0||!Number.isSafeInteger(now)||now<at)return undefined;
  const deadline=at+600_000;
  if(now<deadline)return {mode:"poll",deadline};
  if(recovering&&bound)return {mode:"readback",deadline:now+30_000};
  return undefined;
}

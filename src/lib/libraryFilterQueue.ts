export type LibraryFilters=Record<string,string|boolean>;
type Draft={value:LibraryFilters;expected:string|undefined};
export const filterRevision=(value:unknown):string|undefined=>JSON.stringify(value);

export function createLibraryFilterQueue(
  read:()=>unknown,
  write:(expected:string|undefined,value:LibraryFilters)=>Promise<void>,
  failed:(error:unknown,committed:unknown)=>void,
){
  let pending:Draft|undefined,inFlight:Draft|undefined;
  let baseline:string|undefined,reviewed=false,failures=0;
  let timer:ReturnType<typeof setTimeout>|undefined,writing:Promise<void>|undefined;
  function review():unknown{
    if(pending||inFlight)return {...(pending??inFlight)!.value};
    const current=read();baseline=filterRevision(current);reviewed=true;return current;
  }
  function schedule(value:LibraryFilters){
    if(!reviewed)review();
    const next={...value},revision=filterRevision(next);
    if(revision=== (pending?filterRevision(pending.value):inFlight?filterRevision(inFlight.value):baseline))return;
    pending={value:next,expected:pending?pending.expected:inFlight?filterRevision(inFlight.value):baseline};
    if(timer!==undefined)clearTimeout(timer);
    timer=setTimeout(()=>{void flush();},250);
  }
  function flush():Promise<void>{
    if(timer!==undefined)clearTimeout(timer);timer=undefined;
    if(writing)return writing;
    if(!pending)return Promise.resolve();
    writing=(async()=>{
      while(pending){
        const draft=pending;pending=undefined;inFlight=draft;
        try{
          await write(draft.expected,draft.value);
          baseline=filterRevision(draft.value);
        }catch(error){
          failures++;
          // A dependent draft was reviewed against an uncommitted predecessor.
          // Reapplying it would overwrite an independently changed preference.
          pending=undefined;
          if(timer!==undefined)clearTimeout(timer);timer=undefined;
          const committed=read();baseline=filterRevision(committed);
          inFlight=undefined;
          failed(error,committed);
        }finally{inFlight=undefined;}
      }
    })().finally(()=>{writing=undefined;if(pending)void flush();});
    return writing;
  }
  async function drain(){
    const before=failures;
    for(let turn=0;turn<16;turn++){
      await flush();
      if(failures!==before)throw Error("Library filter persistence failed.");
      if(!pending&&!writing)return;
    }
    throw Error("Library filters are still pending.");
  }
  return {review,schedule,flush,drain};
}

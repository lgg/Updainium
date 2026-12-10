/** Progress is observational, never part of the success or cancellation contract.
 * Deliver independent snapshots and isolate synchronous/rejected observer errors. */
export function notifyObserver<T>(observer:((value:T)=>void)|undefined,value:T):void{
  if(!observer)return;
  try{
    const returned=observer(value);
    void Promise.resolve(returned).catch(report);
  }catch(error){report(error);}
}
function report(error:unknown):void{
  console.error("Progress observer failed",error instanceof Error?error.name:"Error");
}

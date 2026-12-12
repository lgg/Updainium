/** Bound the caller's wait without claiming the underlying operation was cancelled. */
export class ObservationTimeout extends Error {
  constructor(){super("Native observation timed out; its result is unknown.");this.name="ObservationTimeout";}
}
export async function boundedObservation<T>(work:()=>Promise<T>,budgetMs:number):Promise<T>{
  if(!Number.isFinite(budgetMs)||budgetMs<=0)throw new ObservationTimeout();
  let timer:ReturnType<typeof setTimeout>|undefined;
  try{
    const timeout=new Promise<never>((_,reject)=>{timer=setTimeout(()=>reject(new ObservationTimeout()),Math.min(2_147_483_647,budgetMs));});
    return await Promise.race([Promise.resolve().then(work),timeout]);
  }finally{if(timer!==undefined)clearTimeout(timer);}
}

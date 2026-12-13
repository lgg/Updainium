export function throwIfTranslationCancelled(signal?:AbortSignal):void {
  if(signal?.aborted)throw new Error("Translation cancelled.");
}

/** Request cancellation is signalled immediately, but the queue owns the
 * operation until it settles. A late successful reply is never accepted. */
export async function withTranslationCancellation<T>(
  signal:AbortSignal|undefined,run:()=>Promise<T>,cancel:()=>void,
):Promise<T>{
  throwIfTranslationCancelled(signal);
  const onAbort=()=>cancel();
  signal?.addEventListener("abort",onAbort,{once:true});
  try{
    const value=await run();
    throwIfTranslationCancelled(signal);
    return value;
  }finally{
    signal?.removeEventListener("abort",onAbort);
  }
}

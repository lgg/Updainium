/** Serialize manual operations and reserve the gate before awaiting cancellation.
 * The scheduler must not start while a manual operation is active or queued.
 * Nested callers must use the corresponding locked implementation.
 */
export class ManualSyncGate {
  private pending=0;
  private tail:Promise<void>=Promise.resolve();

  get busy():boolean { return this.pending>0; }

  async run<T>(stopAutomatic:()=>Promise<void>, action:()=>Promise<T>):Promise<T>{
    this.pending++;
    const previous=this.tail;
    let release!:()=>void;
    this.tail=new Promise<void>(resolve=>{release=resolve;});
    try{
      await previous;
      await stopAutomatic();
      return await action();
    }finally{
      this.pending--;
      release();
    }
  }
}

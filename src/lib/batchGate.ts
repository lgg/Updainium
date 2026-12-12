/** Controls the boundary between reviewed operations, not a native transaction.
 * Pausing never interrupts an installer; cancelling always releases a paused gate. */
export class BatchGate {
  private paused=false;
  private cancelled=false;
  private skipped=new Set<string>();
  private waiters=new Set<()=>void>();
  get isPaused(){return this.paused;}
  get isCancelled(){return this.cancelled;}
  get skippedIds(){return [...this.skipped];}
  private wake(){for(const resolve of this.waiters)resolve();this.waiters.clear();}
  pause(){if(this.cancelled)return false;this.paused=true;return true;}
  resume(){this.paused=false;this.wake();}
  cancel(){this.cancelled=true;this.resume();}
  skip(id:string){if(this.cancelled||this.skipped.has(id))return false;this.skipped.add(id);this.wake();return true;}
  private decision(id:string,externalCancelled?:()=>boolean):"proceed"|"pause"|"skip"|"cancel"{
    try{if(externalCancelled?.())this.cancel();}catch{this.cancel();}
    return this.cancelled?"cancel":this.skipped.has(id)?"skip":this.paused?"pause":"proceed";
  }
  async wait(id:string,externalCancelled?:()=>boolean):Promise<"proceed"|"skip"|"cancel">{
    let decision=this.decision(id,externalCancelled);
    while(decision==="pause"){
      await new Promise<void>(resolve=>{
        let timer:ReturnType<typeof setTimeout>|undefined;
        const wake=()=>{this.waiters.delete(wake);if(timer!==undefined)clearTimeout(timer);resolve();};
        this.waiters.add(wake);
        // Legacy callback/boolean signals have no subscription API. Poll only
        // while a paused queue is waiting on one of these external signals.
        if(externalCancelled)timer=setTimeout(wake,250);
      });
      decision=this.decision(id,externalCancelled);
    }
    return decision;
  }

  /** Recheck after eligibility observers and publish ownership before yielding. */
  async claim(id:string,eligible:()=>boolean,onClaim:()=>void,externalCancelled?:()=>boolean):Promise<"proceed"|"skip"|"cancel"|"ineligible">{
    for(;;){
      let decision=this.decision(id,externalCancelled);
      if(decision==="pause"){await this.wait(id,externalCancelled);continue;}
      if(decision!=="proceed")return decision;
      const accepted=eligible();
      decision=this.decision(id,externalCancelled);
      if(decision==="pause"){await this.wait(id,externalCancelled);continue;}
      if(decision!=="proceed")return decision;
      if(!accepted)return "ineligible";
      onClaim();
      return "proceed";
    }
  }
}

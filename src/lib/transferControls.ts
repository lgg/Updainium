export type TransferStatus="idle"|"downloading"|"paused"|"cancelling"|"control-unknown"|"installing"|"completed"|"error";
export type TransferAction="pause"|"resume"|"cancel";
export type NativeTransferState="running"|"paused"|"cancelled"|"missing";
export type TransferAttempt={nativeId:string;transferring:boolean;sequence:number;uncertain?:TransferAction};
type Dependencies={
  status:(id:string)=>TransferStatus;
  update:(id:string,status:TransferStatus,error?:string)=>void;
  invoke:(action:TransferAction,nativeId:string,sequence:number)=>Promise<boolean>;
  observe:(nativeId:string,sequence:number)=>Promise<NativeTransferState>;
  timeoutMs?:number;
  cancelled:(id:string)=>boolean;
  delay?:(ms:number)=>Promise<void>;
};

function bounded<T>(call:()=>Promise<T>,ms:number):Promise<T>{
  let timer:ReturnType<typeof setTimeout>;
  const timeout=new Promise<never>((_,reject)=>{timer=setTimeout(()=>reject(Error("Native download control response timed out.")),Math.max(1,ms));});
  return Promise.race([Promise.resolve().then(call),timeout]).finally(()=>clearTimeout(timer));
}

/** Per-attempt native identity and serialized control acknowledgements.
 * A frontend-only phase never sends an IPC to an unregistered transfer. */
export class TransferControls {
  private readonly attempts=new Map<string,TransferAttempt>();
  private readonly tails=new Map<string,Promise<void>>();
  private readonly waiters=new Map<TransferAttempt,Set<()=>void>>();
  private readonly delay:(ms:number)=>Promise<void>;
  private readonly deps:Dependencies;
  constructor(deps:Dependencies){
    this.deps=deps;
    this.delay=deps.delay??(ms=>new Promise(resolve=>setTimeout(resolve,ms)));
  }
  begin(id:string,nativeId:string):TransferAttempt{
    if(this.attempts.has(id))throw Error("Transfer attempt already active.");
    const attempt={nativeId,transferring:false,sequence:0};
    this.attempts.set(id,attempt);
    return attempt;
  }
  finish(id:string,attempt:TransferAttempt):void{
    if(this.attempts.get(id)!==attempt)return;
    this.attempts.delete(id);
    this.tails.delete(id);
    this.wake(attempt);
  }
  private wake(attempt:TransferAttempt):void{
    const pending=this.waiters.get(attempt);
    this.waiters.delete(attempt);
    for(const resolve of pending??[])resolve();
  }
  private waitForChange(attempt:TransferAttempt):Promise<void>{
    return new Promise(resolve=>{
      let pending=this.waiters.get(attempt);
      if(!pending){pending=new Set();this.waiters.set(attempt,pending);}
      const done=()=>{
        clearTimeout(timer);
        pending.delete(done);
        if(!pending.size&&this.waiters.get(attempt)===pending)this.waiters.delete(attempt);
        resolve();
      };
      // External legacy cancellation predicates have no subscription API.
      // Use a real task boundary rather than a retry-delay dependency that
      // can resolve immediately and starve both cancellation and timers.
      const timer=setTimeout(done,100);
      pending.add(done);
    });
  }
  sourceFor(nativeId:string):string|undefined{
    for(const [id,attempt] of this.attempts)if(attempt.transferring&&attempt.nativeId===nativeId)return id;
  }
  current(id:string):TransferAttempt|undefined{return this.attempts.get(id);}
  endTransfer(id:string,attempt:TransferAttempt):void{
    attempt.transferring=false;
    if(this.current(id)===attempt&&attempt.uncertain){
      const intent=attempt.uncertain;attempt.uncertain=undefined;
      this.deps.update(id,intent==="pause"?"paused":intent==="cancel"?"cancelling":"downloading");
    }
    this.wake(attempt);
  }
  async wait(id:string):Promise<void>{
    // Observe queued intent before entering any irreversible operation.
    const attempt=this.attempts.get(id);
    for(;attempt&&this.attempts.get(id)===attempt;){
      const pending=this.tails.get(id);
      if(pending){await pending;continue;}
      if(!["paused","control-unknown"].includes(this.deps.status(id))||this.deps.cancelled(id))return;
      await this.waitForChange(attempt);
    }
  }
  /** Wait and seal the reversible phase in a single synchronous continuation.
   * A queued control cannot slip between a successful wait and the irreversible
   * phase transition, and a later attempt can never inherit this authorization. */
  async seal(id:string):Promise<boolean>{
    const attempt=this.attempts.get(id);
    while(attempt&&this.attempts.get(id)===attempt){
      const pending=this.tails.get(id);
      if(pending){await pending;continue;}
      if(this.deps.cancelled(id))return false;
      const status=this.deps.status(id);
      if(status==="paused"||status==="control-unknown"){await this.waitForChange(attempt);continue;}
      if(status==="installing")return true;
      if(status!=="downloading")return false;
      this.deps.update(id,"installing");
      return true;
    }
    return false;
  }
  request(id:string,action:TransferAction):Promise<void>{
    const attempt=this.attempts.get(id);
    if(!attempt)return Promise.resolve();
    const previousTail=this.tails.get(id);
    const current=()=>this.attempts.get(id)===attempt;
    const run=async()=>{
      if(!current())return;
      const previous=this.deps.status(id);
      if(previous!=="control-unknown"&&(action==="pause"?previous!=="downloading":action==="resume"?previous!=="paused":previous!=="downloading"&&previous!=="paused"))return;
      const next=action==="pause"?"paused":action==="resume"?"downloading":"cancelling";
      const sequence=++attempt.sequence;
      const timeout=Math.max(1,this.deps.timeoutMs??3000);
      const deadline=performance.now()+timeout;
      attempt.uncertain=undefined;
      this.deps.update(id,next);
      try{
        for(let retry=0;attempt.transferring&&current();retry++){
          const remaining=deadline-performance.now();
          if(remaining<=0)throw Error("Native download control response timed out.");
          const accepted=await bounded(()=>this.deps.invoke(action,attempt.nativeId,sequence),remaining);
          if(!attempt.transferring||!current())return;
          if(accepted===true)return;
          if(accepted!==false)throw Error("Invalid native download control acknowledgement.");
          if(retry>=39){
            // A negative acknowledgement is not proof of the previous state
            // when the previous command itself had an uncertain outcome.
            if(previous==="control-unknown")throw Error("Native download control is still unconfirmed.");
            this.deps.update(id,previous,"Native download control was not registered; retry the action.");
            return;
          }
          await this.delay(25);
        }
      }catch(error){
        if(!current())return;
        const detail=error instanceof Error?error.message:String(error);
        if(!attempt.transferring)return; // The requested intent is now local.
        attempt.uncertain=action;
        let observed:NativeTransferState|undefined;
        // Native read-back fences this exact sequence: an outstanding older
        // command can no longer mutate after a successful observation.
        try{observed=await bounded(()=>this.deps.observe(attempt.nativeId,sequence),timeout);}catch{/* An uncertain acknowledgement cannot grant mutation consent. */}
        if(!current()||!attempt.transferring)return;
        if(observed==="running"||observed==="paused"||observed==="cancelled"){
          attempt.uncertain=undefined;
          this.deps.update(id,observed==="running"?"downloading":observed==="paused"?"paused":"cancelling",detail);
        }else this.deps.update(id,"control-unknown",detail);
      }
    };
    const task=(previousTail??Promise.resolve()).then(run);
    const tail=task.finally(()=>{
      if(this.tails.get(id)===tail)this.tails.delete(id);
      this.wake(attempt);
    });
    this.tails.set(id,tail);
    return tail;
  }
}

export type TransferStatus="idle"|"downloading"|"paused"|"cancelling"|"installing"|"completed"|"error";
export type TransferAction="pause"|"resume"|"cancel";
export type TransferAttempt={nativeId:string;transferring:boolean};
type Dependencies={
  status:(id:string)=>TransferStatus;
  update:(id:string,status:TransferStatus,error?:string)=>void;
  invoke:(action:TransferAction,nativeId:string)=>Promise<boolean>;
  cancelled:(id:string)=>boolean;
  delay?:(ms:number)=>Promise<void>;
};

/** Per-attempt native identity and serialized control acknowledgements.
 * A frontend-only phase never sends an IPC to an unregistered transfer. */
export class TransferControls {
  private readonly attempts=new Map<string,TransferAttempt>();
  private readonly tails=new Map<string,Promise<void>>();
  private readonly delay:(ms:number)=>Promise<void>;
  private readonly deps:Dependencies;
  constructor(deps:Dependencies){
    this.deps=deps;
    this.delay=deps.delay??(ms=>new Promise(resolve=>setTimeout(resolve,ms)));
  }
  begin(id:string,nativeId:string):TransferAttempt{
    if(this.attempts.has(id))throw Error("Transfer attempt already active.");
    const attempt={nativeId,transferring:false};
    this.attempts.set(id,attempt);
    return attempt;
  }
  finish(id:string,attempt:TransferAttempt):void{
    if(this.attempts.get(id)!==attempt)return;
    this.attempts.delete(id);
    this.tails.delete(id);
  }
  sourceFor(nativeId:string):string|undefined{
    for(const [id,attempt] of this.attempts)if(attempt.transferring&&attempt.nativeId===nativeId)return id;
  }
  current(id:string):TransferAttempt|undefined{return this.attempts.get(id);}
  async wait(id:string):Promise<void>{
    // Observe queued intent before entering any irreversible operation.
    const attempt=this.attempts.get(id);
    for(;attempt&&this.attempts.get(id)===attempt;){
      const pending=this.tails.get(id);
      if(pending){await pending;continue;}
      if(this.deps.status(id)!=="paused"||this.deps.cancelled(id))return;
      await this.delay(100);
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
      if(status==="paused"){await this.delay(100);continue;}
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
      if(action==="pause"?previous!=="downloading":action==="resume"?previous!=="paused":previous!=="downloading"&&previous!=="paused")return;
      const next=action==="pause"?"paused":action==="resume"?"downloading":"cancelling";
      this.deps.update(id,next);
      try{
        for(let retry=0;attempt.transferring&&current();retry++){
          const accepted=await this.deps.invoke(action,attempt.nativeId);
          if(accepted!==false||!attempt.transferring||!current())return;
          if(retry>=39)throw Error("Native download control was not registered; retry the action.");
          await this.delay(25);
        }
      }catch(error){
        if(current()&&this.deps.status(id)===next)this.deps.update(id,previous,error instanceof Error?error.message:String(error));
      }
    };
    const task=(previousTail??Promise.resolve()).then(run);
    const tail=task.finally(()=>{if(this.tails.get(id)===tail)this.tails.delete(id);});
    this.tails.set(id,tail);
    return tail;
  }
}

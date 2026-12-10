type Entry={signature:string;promise:Promise<void>};
type CheckOptions={
  current:()=>boolean;
  execute:(current:()=>boolean)=>Promise<void>;
  start?:()=>void;
  finish?:()=>void;
};

/** Only the latest matching request owns its result and completion.
 * Equal requests share one promise. */
export class SourceChecks {
  private entries=new Map<string,Entry>();
  has(id:string):boolean{return this.entries.has(id);}
  pending(id:string):Promise<void>|undefined{return this.entries.get(id)?.promise;}
  run(id:string,signature:string,options:CheckOptions):Promise<void>{
    const existing=this.entries.get(id);
    if(existing?.signature===signature)return existing.promise;
    const current=()=>this.entries.get(id)?.promise===promise&&options.current();
    const promise=Promise.resolve().then(async()=>{
      if(current())await options.execute(current);
    }).finally(()=>{
      if(this.entries.get(id)?.promise!==promise)return;
      this.entries.delete(id);
      options.finish?.();
    });
    this.entries.set(id,{signature,promise});
    options.start?.();
    return promise;
  }
}

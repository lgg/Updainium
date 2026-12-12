type QueryKind="installed"|"updates";
export class NativeInventoryBatch<T> {
  private depth=0;
  private entries=new Map<string,Promise<T>>();
  async withBatch<R>(action:()=>Promise<R>):Promise<R>{
    this.depth++;
    try{return await action();}
    finally{if(--this.depth===0)this.entries.clear();}
  }
  read(manager:string,kind:QueryKind,fetch:()=>Promise<T>):Promise<T>{
    const key=manager+":"+kind;
    const existing=this.entries.get(key);
    if(existing)return existing;
    const promise=Promise.resolve().then(fetch).finally(()=>{
      if(this.depth===0&&this.entries.get(key)===promise)this.entries.delete(key);
    });
    this.entries.set(key,promise);
    return promise;
  }
  invalidate(manager:string):void{
    this.entries.delete(manager+":installed");
    this.entries.delete(manager+":updates");
  }
}

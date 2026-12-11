import {validSourceId} from "./sourceId.ts";
export type OperationKind = "install" | "update" | "rollback" | "uninstall" | "predownload" | "self-update";
type Pending = {id:string; kind:OperationKind; owner?:symbol; start:()=>void; reject:(reason:Error)=>void};
export class OperationCoordinator {
  private active: {id:string;kind:OperationKind} | null = null;
  private pending: Pending[] = [];
  private readonly capacity:number;
  constructor(capacity=32) {
    if(!Number.isSafeInteger(capacity)||capacity<0||capacity>1000)throw Error("Invalid operation queue capacity.");
    this.capacity=capacity;
  }
  get snapshot(){return {active:this.active?{...this.active}:null,queued:this.pending.map(({id,kind})=>({id,kind}))};}
  run<T>(id:string,kind:OperationKind,operation:()=>Promise<T>,owner?:symbol):Promise<T>{
    if(!validSourceId(id)||!["install","update","rollback","uninstall","predownload","self-update"].includes(kind)||typeof operation!=="function")return Promise.reject(Error("Invalid queued operation."));
    if(this.active?.id===id || this.pending.some(item=>item.id===id))return Promise.reject(new Error("An operation for this application is already queued or running."));
    if(this.active&&this.pending.length>=this.capacity)return Promise.reject(new Error("Operation queue is full."));
    return new Promise<T>((resolve,reject)=>{
      const start=()=>{
        this.active={id,kind};
        const release=()=>{this.active=null;this.pending.shift()?.start();};
        void (async () => operation())().then(value=>{release();resolve(value);},error=>{release();reject(error);});
      };
      if(this.active)this.pending.push({id,kind,owner,start,reject});else start();
    });
  }
  cancelQueued(id:string,owner?:symbol):boolean{
    const index=this.pending.findIndex(item=>item.id===id&&item.owner===owner);
    if(index<0)return false;
    this.pending.splice(index,1)[0].reject(new Error("Operation cancelled before execution."));
    return true;
  }
}
export const operationCoordinator = new OperationCoordinator();

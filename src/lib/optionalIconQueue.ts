/** Optional public presentation work never occupies the release-check lane. */
export class OptionalIconQueue {
  private active=0;
  private waiting:Array<()=>void>=[];
  private pending=new Map<string,Promise<string|null>>();
  private cache=new Map<string,{value:string|null;expires:number}>();
  private readonly concurrency:number;
  private readonly capacity:number;
  private readonly ttl:number;
  private readonly clock:()=>number;
  constructor(concurrency=2,capacity=128,ttl=600_000,clock=()=>Date.now()){
    this.concurrency=concurrency;this.capacity=capacity;this.ttl=ttl;this.clock=clock;
  }
  request(key:string,load:()=>Promise<string|null>):Promise<string|null>{
    const cached=this.cache.get(key);
    if(cached&&cached.expires>this.clock())return Promise.resolve(cached.value);
    this.cache.delete(key);
    const existing=this.pending.get(key);
    if(existing)return existing;
    if(this.pending.size>=this.capacity)return Promise.resolve(null);
    const result=new Promise<string|null>(resolve=>{
      this.waiting.push(()=>{
        this.active++;
        void Promise.resolve().then(load).catch(()=>null).then(value=>{
          this.cache.set(key,{value,expires:this.clock()+this.ttl});
          while(this.cache.size>this.capacity)this.cache.delete(this.cache.keys().next().value!);
          resolve(value);
        }).finally(()=>{
          this.active--;this.pending.delete(key);this.pump();
        });
      });
    });
    this.pending.set(key,result);
    this.pump();
    return result;
  }
  private pump(){while(this.active<this.concurrency&&this.waiting.length)this.waiting.shift()!();}
}
export const publicRepositoryIcons=new OptionalIconQueue();

import type { NativeQueryResult } from "./packageIdentity.ts";
export type SearchSource = "github" | string;
export type SearchOutcome<T> = {source:string;value:T;error?:never}|{source:string;error:string;value?:never};
export async function searchSelected<T>(sources:readonly string[],query:string,request:(source:string,query:string)=>Promise<T>,active:()=>boolean,onResult:(result:SearchOutcome<T>)=>void,concurrency=2):Promise<void>{
  const unique=[...new Set(sources)].slice(0,13);
  if(!query.trim()||new TextEncoder().encode(query).length>256)throw new Error("Invalid search query.");
  let cursor=0;
  async function worker(){
    while(active()&&cursor<unique.length){
      const source=unique[cursor++];
      let result:SearchOutcome<T>;
      try{result={source,value:await request(source,query)};}
      catch(error){result={source,error:error instanceof Error?error.message:String(error)};}
      if(active())onResult(result);
    }
  }
  await Promise.all(Array.from({length:Math.min(unique.length,Math.max(1,Math.min(3,Math.floor(concurrency)||1)))},worker));
}
export function nativeSearchRows(result:NativeQueryResult,manager:string){
  if(result.manager!==manager||!Array.isArray(result.packages))throw new Error("Invalid native search response.");
  return result.packages.filter(row=>typeof row.id==="string"&&row.id.length<=256).slice(0,1000);
}

export class SearchCache<T>{
  private entries=new Map<string,{value:T;expires:number}>();
  private readonly capacity:number;
  private readonly ttl:number;
  private readonly clock:()=>number;
  constructor(capacity=12,ttl=120000,clock=Date.now){this.capacity=Math.max(1,Math.floor(capacity)||1);this.ttl=Math.max(0,ttl);this.clock=clock;}
  get(source:string,query:string):T|undefined{
    const key=JSON.stringify([source,query]),entry=this.entries.get(key);
    if(!entry)return;
    if(entry.expires<=this.clock()){this.entries.delete(key);return;}
    this.entries.delete(key);this.entries.set(key,entry);return entry.value;
  }
  put(source:string,query:string,value:T){
    const key=JSON.stringify([source,query]);this.entries.delete(key);
    this.entries.set(key,{value,expires:this.clock()+this.ttl});
    while(this.entries.size>this.capacity){const oldest=this.entries.keys().next();if(oldest.done)break;this.entries.delete(oldest.value);}
  }
  clear(){this.entries.clear();}
}

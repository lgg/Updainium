import type {NativePackage, NativeQueryResult} from "./packageIdentity.ts";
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
const textField=(value:unknown):value is string=>typeof value==="string"&&value.length>0&&value.trim()===value&&new TextEncoder().encode(value).length<=256&&!/[\x00-\x1f\x7f-\x9f]/.test(value);
const optionalFields=["version","source","scope","variant","channel","repository"] as const;
export function nativeSearchPage(result:NativeQueryResult,manager:string):{rows:NativePackage[];partial:boolean}{
  if(!result||result.manager!==manager||!Array.isArray(result.packages)||typeof result.truncated!=="boolean")throw Error("Invalid native search response.");
  let partial=result.truncated||result.packages.length>1000;
  const rows:NativePackage[]=[];
  for(const item of result.packages.slice(0,1000)){
    if(!item||typeof item!=="object"||!textField(item.id)){partial=true;continue;}
    const row:NativePackage={id:item.id};
    let valid=true;
    for(const field of optionalFields){
      const value=item[field];
      // Native Rust Option fields may be null; preserve absence without
      // turning an arbitrary non-string into a trusted package attribute.
      if(value==null)continue;
      if(!textField(value)){valid=false;break;}
      row[field]=value;
    }
    if(!valid){partial=true;continue;}
    rows.push(row);
  }
  return {rows,partial};
}
export function nativeSearchRows(result:NativeQueryResult,manager:string){return nativeSearchPage(result,manager).rows;}

/** Resolution may add architecture or tap, but may not substitute another
 * package or silently discard conflicting/invalid metadata. */
export function resolvedNativeRows(result:NativeQueryResult,manager:string,requested:NativePackage):NativePackage[]{
  const page=nativeSearchPage(result,manager);
  if(page.partial||!page.rows.length||!requested.source)throw Error("Native package identity could not be resolved.");
  const seen=new Set<string>();
  for(const row of page.rows){
    const same=manager==="apt"&&requested.source==="apt"&&row.scope==="system"&&
      row.id.split(":").length===2&&row.id.split(":")[0]===requested.id&&!!row.version||
      manager==="homebrew"&&["formula","cask"].includes(requested.source)&&row.scope==="prefix"&&
      row.id.split("/").length===3&&(row.id===requested.id||row.id.split("/").at(-1)===requested.id);
    const key=JSON.stringify([row.id,row.source,row.scope,row.variant]);
    if(!same||row.source!==requested.source||seen.has(key))throw Error("Native package resolution conflicts with the selected identity.");
    seen.add(key);
  }
  if(manager==="homebrew"&&page.rows.length!==1||manager==="apt"&&page.rows.length>64)throw Error("Native package identity is ambiguous.");
  return page.rows;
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

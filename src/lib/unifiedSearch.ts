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
  return result.packages.filter(row=>typeof row.id==="string"&&row.id.length<=256).slice(0,250);
}

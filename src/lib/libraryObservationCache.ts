export class LibraryObservationCache<T>{
  private rows=new Map<string,{binding:string;at:number;value:T}>();
  private readonly limit:number;private readonly ttl:number;
  constructor(limit=1000,ttl=30_000){this.limit=limit;this.ttl=ttl;}
  get(id:string,binding:string,now=Date.now()){
    const entry=this.rows.get(id);
    if(!entry||entry.binding!==binding||entry.at>now||now-entry.at>=this.ttl){this.rows.delete(id);return undefined;}
    return entry;
  }
  put(id:string,binding:string,value:T,at=Date.now()){
    this.rows.delete(id);this.rows.set(id,{binding,at,value});
    while(this.rows.size>this.limit)this.rows.delete(this.rows.keys().next().value!);
  }
  invalidate(id:string){this.rows.delete(id);}
  clear(){this.rows.clear();}
  retain(ids:ReadonlySet<string>){for(const id of this.rows.keys())if(!ids.has(id))this.rows.delete(id);}
}

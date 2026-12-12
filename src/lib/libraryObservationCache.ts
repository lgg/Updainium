export class LibraryObservationCache<T>{
  private rows=new Map<string,{binding:string;at:number;value:T}>();
  constructor(private readonly limit=1000,private readonly ttl=30_000){}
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
  retain(ids:ReadonlySet<string>){for(const id of this.rows.keys())if(!ids.has(id))this.rows.delete(id);}
}

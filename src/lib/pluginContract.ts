/** Validate manifest-relative paths before accessing plugin storage. */
export function pluginRelativePath(value:unknown):string{
  if(typeof value!=="string"||!value||value.length>240||/[\\:<>|?*"\x00-\x1f\x7f-\x9f]/.test(value))throw Error("Invalid plugin path");
  const parts=value.split("/");
  if(parts.length>12||parts.some(part=>!part||part==="."||part===".."||/[. ]$/.test(part)||/^(con|prn|aux|nul|conin\$|conout\$|com[0-9¹²³]|lpt[0-9¹²³])$/i.test(part.split(".")[0].trimEnd())))throw Error("Invalid plugin path");
  if(!/\.(?:m?js|json)$/i.test(value))throw Error("Unsupported plugin file type");
  return value;
}


type EngineVersion={core:bigint[];specified:number;pre:string[]};
function engineVersion(raw:string,partial:boolean):EngineVersion|undefined{
  if(raw.length>256||raw.trim()!==raw||/[\x00-\x1f\x7f-\x9f]/.test(raw))return;
  const m=raw.match(/^v?((?:0|[1-9]\d{0,31})(?:\.(?:0|[1-9]\d{0,31})){0,2})(?:-([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?$/);
  if(!m)return;
  const core=m[1].split(".").map(BigInt),specified=core.length,pre=m[2]?.split(".")??[];
  if((!partial||pre.length>0)&&specified!==3||pre.some(p=>/^0\d+$/.test(p)))return;
  while(core.length<3)core.push(0n);
  return {core,specified,pre};
}
function engineCompare(a:EngineVersion,b:EngineVersion):number{
  for(let i=0;i<3;i++){if(a.core[i]!==b.core[i])return a.core[i]<b.core[i]?-1:1;}
  if(!a.pre.length||!b.pre.length)return Number(!a.pre.length)-Number(!b.pre.length);
  for(let i=0;i<Math.max(a.pre.length,b.pre.length);i++){
    const x=a.pre[i],y=b.pre[i];
    if(x===undefined||y===undefined)return x===undefined?-1:1;
    if(x===y)continue;
    const nx=/^\d+$/.test(x),ny=/^\d+$/.test(y);
    if(nx&&ny)return BigInt(x)<BigInt(y)?-1:1;
    if(nx!==ny)return nx?-1:1;
    return x<y?-1:1;
  }
  return 0;
}
export function satisfiesEngine(appVersion:string,requirement:unknown):boolean{
  if(typeof appVersion!=="string"||typeof requirement!=="string"||requirement.length>256)return false;
  const app=engineVersion(appVersion,false),req=requirement.trim();
  if(!app)return false;
  if(req==="*")return app.pre.length===0;
  const m=req.match(/^(\^|~|>=|<=|>|<|=)?\s*(\S+)$/);
  if(!m)return false;
  const target=engineVersion(m[2],true);
  if(!target)return false;
  const op=m[1]??"=",cmp=engineCompare(app,target);
  const samePrefix=app.core.slice(0,target.specified).every((part,i)=>part===target.core[i]);
  if(app.pre.length&&(!target.pre.length||!app.core.every((part,i)=>part===target.core[i])))return false;
  if(op==="^"){
    const first=target.core.findIndex(v=>v!==0n);
    const bound=first<0?target.specified-1:Math.min(first,target.specified-1);
    return cmp>=0&&app.core.slice(0,bound+1).every((v,i)=>v===target.core[i]);
  }
  if(op==="~")return cmp>=0&&app.core.slice(0,Math.min(2,target.specified)).every((v,i)=>v===target.core[i]);
  if(op===">=")return cmp>=0;
  if(op==="<")return cmp<0;
  if(op===">")return cmp>0&&(target.specified===3||!samePrefix);
  if(op==="<=")return cmp<=0||target.specified<3&&samePrefix;
  return target.specified<3?samePrefix:cmp===0;
}

export function compatiblePluginManifest(value:unknown,appVersion:string):boolean{
  if(!value||typeof value!=="object"||Array.isArray(value))return false;
  const row=value as Record<string,unknown>;
  if(typeof row.id!=="string"||row.id.trim()!==row.id||!/^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/.test(row.id)||["constructor","prototype","__proto__"].includes(row.id))return false;
  if(row.main!==undefined){try{pluginRelativePath(row.main);}catch{return false;}}
  if(row.contributes!==undefined){
    if(!row.contributes||typeof row.contributes!=="object"||Array.isArray(row.contributes))return false;
    const c=row.contributes as Record<string,unknown>;
    if(c.providers!==undefined&&!Array.isArray(c.providers))return false;
    if(c.commands!==undefined&&!Array.isArray(c.commands))return false;
    if(c.keybindings!==undefined&&(!c.keybindings||typeof c.keybindings!=="object"))return false;
  }
  if(row.engines===undefined)return true;
  if(!row.engines||typeof row.engines!=="object"||Array.isArray(row.engines))return false;
  const engine=(row.engines as Record<string,unknown>).updainium;
  return engine===undefined||satisfiesEngine(appVersion,engine);
}

/** Roll back all contributions in reverse order, even when a disposer fails. */
export async function activateContributions(activate:(disposers:(()=>void)[])=>Promise<void>):Promise<(()=>void)[]>{
  const disposers:(()=>void)[]=[];
  try{await activate(disposers);return disposers;}
  catch(error){
    const failures:unknown[]=[error];
    for(const dispose of disposers.reverse()){
      try{dispose();}catch(failure){failures.push(failure);}
    }
    if(failures.length>1)throw new AggregateError(failures,"Plugin activation and rollback failed");
    throw error;
  }
}

export type PluginDirectoryEntry={name:string;isDirectory:boolean;isFile:boolean;isSymlink:boolean};
export function pluginDirectoryEntries(entries:readonly PluginDirectoryEntry[]):PluginDirectoryEntry[]{
  if(entries.length>1024)throw Error("Plugin directory exceeds the entry limit");
  return entries.filter(entry=>{
    if(entry.isSymlink||entry.isDirectory===entry.isFile||typeof entry.name!=="string"||entry.name.includes("/"))return false;
    try{pluginRelativePath(entry.isDirectory?entry.name+"/index.js":entry.name);return entry.isDirectory||entry.name.endsWith(".js");}catch{return false;}
  }).sort((a,b)=>a.name<b.name?-1:a.name>b.name?1:0);
}

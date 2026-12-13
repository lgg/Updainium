import { t } from "./i18n.ts";
import {throwIfTranslationCancelled,withTranslationCancellation} from "./translationCancellation.ts";
import { MAX_RECORD_BYTES, parseRecords, resolveRoute, type ModelRecord } from "./translationMetadata.ts";
export { parseRecords, resolveRoute } from "./translationMetadata.ts";
import {MANIFEST_TTL,reviewedManifest,PipelineBudget,type CachedManifest} from "./translationBudget.ts";
import {MAX_CACHED_MODEL_BYTES,readModelCacheIndex,planModelCacheWrite} from "./translationCachePolicy.ts";

const PROD_ENDPOINT = "https://firefox.settings.services.mozilla.com";
const COLLECTION = "translations-models-v2";
const CDN_ROOT = "https://firefox-settings-attachments.cdn.mozilla.net";
const SUPPORTED_MAJOR = 3;

const DB_NAME = "updainium-translation-models";
const DB_VERSION = 3;
const STORE_NAME = "files";

const MODEL_STORE="models";
const INDEX_KEY="index-v1";
const MAX_MODEL_BYTES=MAX_CACHED_MODEL_BYTES;
const CACHE_TIMEOUT=5000;
function openDB():Promise<IDBDatabase>{
  return new Promise((resolve,reject)=>{
    const request=indexedDB.open(DB_NAME,DB_VERSION);
    let settled=false;
    const finish=(error?:unknown)=>{
      if(settled)return;
      settled=true;clearTimeout(timer);
      if(error)reject(error);else resolve(request.result);
    };
    const timer=setTimeout(()=>finish(new Error("Translation cache open timed out.")),CACHE_TIMEOUT);
    request.onupgradeneeded=()=>{
      if(settled){request.transaction?.abort();return;}
      if(!request.result.objectStoreNames.contains(STORE_NAME))request.result.createObjectStore(STORE_NAME);
      else request.transaction!.objectStore(STORE_NAME).clear();
      // Version 2 held unindexed model buffers. Drop only the disposable translation cache.
      if(!request.result.objectStoreNames.contains(MODEL_STORE))request.result.createObjectStore(MODEL_STORE);
    };
    request.onsuccess=()=>{if(settled)request.result.close();else finish();};
    request.onerror=()=>finish(request.error??new Error("Translation cache unavailable."));
    request.onblocked=()=>finish(new Error("Translation cache is blocked by another window."));
  });
}
async function cacheTransaction<T>(mode:IDBTransactionMode,run:(store:IDBObjectStore)=>IDBRequest<T>):Promise<T>{
  const db=await openDB();
  try{
    return await new Promise<T>((resolve,reject)=>{
      const tx=db.transaction(STORE_NAME,mode);
      let value:T;
      let settled=false;
      const finish=(error?:unknown)=>{if(settled)return;settled=true;clearTimeout(timer);if(error)reject(error);else resolve(value);};
      const timer=setTimeout(()=>{finish(new Error("Translation cache transaction timed out."));try{tx.abort();}catch{}},CACHE_TIMEOUT);
      tx.oncomplete=()=>finish();
      tx.onerror=()=>finish(tx.error??new Error("Translation cache transaction failed."));
      tx.onabort=()=>finish(tx.error??new Error("Translation cache transaction aborted."));
      try{const req=run(tx.objectStore(STORE_NAME));req.onsuccess=()=>{value=req.result;};req.onerror=()=>finish(req.error??new Error("Translation cache request failed."));}
      catch(error){finish(error);try{tx.abort();}catch{}}
    });
  }finally{db.close();}
}
async function indexedModels<T>(mode:IDBTransactionMode,initial:T,run:(store:IDBObjectStore,raw:unknown,save:(value:T)=>void)=>void):Promise<T>{
  const db=await openDB();
  try{return await new Promise<T>((resolve,reject)=>{
    const tx=db.transaction(MODEL_STORE,mode);const store=tx.objectStore(MODEL_STORE);
    let value=initial,settled=false;
    const finish=(error?:unknown)=>{if(settled)return;settled=true;clearTimeout(timer);if(error)reject(error);else resolve(value);};
    const timer=setTimeout(()=>{try{tx.abort();}catch{}finish(Error("Translation model cache transaction timed out."));},CACHE_TIMEOUT);
    tx.oncomplete=()=>finish();
    tx.onerror=()=>finish(tx.error??Error("Translation model cache transaction failed."));
    tx.onabort=()=>finish(tx.error??Error("Translation model cache transaction aborted."));
    const request=store.get(INDEX_KEY);
    request.onsuccess=()=>{
      if(settled)return;
      try{run(store,request.result,next=>{value=next;});}
      catch(error){try{tx.abort();}catch{}finish(error);}
    };
  });}finally{db.close();}
}
async function getCachedFile(key:string,limit:number):Promise<Uint8Array|null>{
  try{return await indexedModels<Uint8Array|null>("readonly",null,(store,raw,save)=>{
    const row=readModelCacheIndex(raw)?.find(item=>item.key===key);
    if(!row||row.bytes>Math.min(MAX_MODEL_BYTES,limit))return;
    const request=store.get(key);
    request.onsuccess=()=>{const bytes:unknown=request.result;if(bytes instanceof Uint8Array&&bytes.byteLength===row.bytes)save(bytes);};
  });}catch{return null;}
}
async function setCachedFile(key:string,data:Uint8Array):Promise<void>{
  try{await indexedModels("readwrite",undefined,(store,raw)=>{
    const index=readModelCacheIndex(raw);
    const plan=planModelCacheWrite(index??[],key,data.byteLength);
    if(!index)store.clear(); // Unknown legacy/corrupt cache contents are not accounted for.
    for(const evicted of plan.evict)store.delete(evicted);
    store.put(data,key);store.put(plan.rows,INDEX_KEY);
  });}catch{/* Cache failure must not block translation. */}
}
const MANIFEST_KEY="metadata-manifest-v1";
async function getManifest(src:string,trg:string){
 try{return reviewedManifest(await cacheTransaction("readonly",store=>store.get(MANIFEST_KEY)),src,trg);}catch{return undefined;}
}
async function rememberManifest(value:CachedManifest){
 try{await cacheTransaction("readwrite",store=>store.put(value,MANIFEST_KEY));}catch{/* Downloaded files are not advertised as available without a validated manifest. */}
}
export async function fetchRecords(signal?:AbortSignal):Promise<string>{
  throwIfTranslationCancelled(signal);
  const url=`${PROD_ENDPOINT}/v1/buckets/main/collections/${COLLECTION}/records`;
  const controller=new AbortController();
  const abort=()=>controller.abort();signal?.addEventListener("abort",abort,{once:true});
  const timer=setTimeout(()=>controller.abort(),30000);
  try{
    const res=await fetch(url,{signal:controller.signal});
    if(!res.ok||!res.body)throw Error(`Failed to fetch records: ${res.status}`);
    const reader=res.body.getReader(),decoder=new TextDecoder();
    let result="",bytes=0;
    try{
      while(true){const {done,value}=await reader.read();if(done)break;bytes+=value.byteLength;if(bytes>MAX_RECORD_BYTES)throw Error("Translation metadata exceeds size budget.");result+=decoder.decode(value,{stream:true});}
      return result+decoder.decode();
    }finally{void reader.cancel().catch(()=>{});reader.releaseLock();}
  }finally{clearTimeout(timer);signal?.removeEventListener("abort",abort);}
}
function cdnUrl(location: string): string {
  return `${CDN_ROOT}/${location}`;
}

function versionKey(v: string): number[] {
  return v.split(".").map((p) => {
    const n = parseInt(p, 10);
    return isNaN(n) ? 0 : n;
  });
}

function compareVersionKey(a: number[], b: number[]): number {
  const n = Math.min(a.length, b.length);
  for (let i = 0; i < n; i++) {
    if (a[i] !== b[i]) return a[i] < b[i] ? -1 : 1;
  }
  return a.length - b.length;
}

function versionSupported(version: string): boolean {
  return versionKey(version)[0] === SUPPORTED_MAJOR;
}

function pick(records: ModelRecord[], fileType: string, src: string, trg: string): ModelRecord | undefined {
  let best: ModelRecord | undefined;
  let bestKey: number[] | undefined;
  for (const r of records) {
    if (r.fileType !== fileType || r.sourceLanguage !== src || r.targetLanguage !== trg || !versionSupported(r.version)) continue;
    const key = versionKey(r.version);
    if (best === undefined || compareVersionKey(key, bestKey!) > 0) {
      best = r;
      bestKey = key;
    }
  }
  return best;
}

async function downloadAndDecompressModel(url:string,expectedHash:string|null,expectedCompressedHash:string|null,maxOutputBytes:number,signal?:AbortSignal):Promise<Uint8Array>{
  const {invoke}=await import("@tauri-apps/api/core");
  // Tauri command argument names are camelCase.
  const requestId=crypto.randomUUID();
  const bytes=await withTranslationCancellation(signal,()=>invoke<ArrayBuffer>("download_and_decompress_model",{url,expectedHash,expectedCompressedHash,maxOutputBytes,requestId}),()=>{void invoke("cancel_translation_model",{requestId}).catch(console.error);});
  const result=new Uint8Array(bytes);
  if(!result.length||result.byteLength>Math.min(MAX_MODEL_BYTES,maxOutputBytes))throw Error("Invalid translation model size.");
  return result;
}

async function sha256Hex(data: Uint8Array): Promise<string> {
  const hash = await crypto.subtle.digest("SHA-256", data as BufferSource);
  return Array.from(new Uint8Array(hash)).map(b => b.toString(16).padStart(2, "0")).join("");
}

async function ensureFile(record:ModelRecord,budget:PipelineBudget,offlineOnly:boolean,onProgress?:(done:number,total?:number)=>void,signal?:AbortSignal):Promise<Uint8Array>{
  throwIfTranslationCancelled(signal);
  const limit=Math.min(MAX_MODEL_BYTES,budget.remaining);
  if(limit<=0)throw Error("Translation pipeline exceeds aggregate model budget.");
  if(record.decompressedHash){
    const cached=await getCachedFile(record.decompressedHash,limit);
    if(cached&&await sha256Hex(cached)===record.decompressedHash){throwIfTranslationCancelled(signal);budget.consume(cached.byteLength);return cached;}
  }
  throwIfTranslationCancelled(signal);
  if(offlineOnly)throw Error("Verified translation model is not available offline.");
  onProgress?.(0);
  const bytes=await downloadAndDecompressModel(cdnUrl(record.location),record.decompressedHash,record.compressedHash,limit,signal);
  budget.consume(bytes.byteLength);
  if(record.decompressedHash){
    if(await sha256Hex(bytes)!==record.decompressedHash)throw Error("Translation model checksum mismatch.");
    throwIfTranslationCancelled(signal);
    await setCachedFile(record.decompressedHash,bytes);
  }
  throwIfTranslationCancelled(signal);
  onProgress?.(bytes.byteLength,bytes.byteLength);
  return bytes;
}

async function ensureModel(
  records: ModelRecord[],
  src: string,
  trg: string,
  budget:PipelineBudget,
  offlineOnly:boolean,
  onProgress?: (name: string, done: number, total?: number) => void,
  signal?:AbortSignal,
): Promise<{ model: Uint8Array; srcVocab: Uint8Array; trgVocab: Uint8Array; lex?: Uint8Array }> {
  const modelRecord = pick(records, "model", src, trg);
  if (!modelRecord) throw new Error(`no model for ${src}-${trg}`);

  const modelBytes = await ensureFile(modelRecord,budget,offlineOnly, (done, total) => onProgress?.(modelRecord.name, done, total),signal);

  let srcVocab: Uint8Array;
  let trgVocab: Uint8Array;
  const shared = pick(records, "vocab", src, trg);
  if (shared) {
    const vocabBytes = await ensureFile(shared,budget,offlineOnly, (done, total) => onProgress?.(shared.name, done, total),signal);
    srcVocab = vocabBytes;
    trgVocab = vocabBytes;
  } else {
    const sv = pick(records, "srcvocab", src, trg);
    if (!sv) throw new Error(`no vocab/srcvocab for ${src}-${trg}`);
    const tv = pick(records, "trgvocab", src, trg);
    if (!tv) throw new Error(`no trgvocab for ${src}-${trg}`);
    srcVocab = await ensureFile(sv,budget,offlineOnly, (done, total) => onProgress?.(sv.name, done, total),signal);
    trgVocab = await ensureFile(tv,budget,offlineOnly, (done, total) => onProgress?.(tv.name, done, total),signal);
  }

  const lexRecord = pick(records, "lex", src, trg);
  const lex = lexRecord ? await ensureFile(lexRecord,budget,offlineOnly, (done, total) => onProgress?.(lexRecord.name, done, total),signal) : undefined;

  return { model: modelBytes, srcVocab, trgVocab, lex };
}

let worker:Worker|null=null;
let generation=0;
let nextRequestId=1;
type Pending={resolve:(value:any)=>void;reject:(error:Error)=>void;timer:ReturnType<typeof setTimeout>};
const pendingRequests=new Map<number,Pending>();
let loadedKey:string|null=null;
let loadedPivot:string|undefined;
let loadQueue:Promise<unknown>=Promise.resolve();
let queued=0;
function enqueue<T>(operation:()=>Promise<T>):Promise<T>{
  if(queued>=8)return Promise.reject(Error("Translation request queue is full."));
  queued++;
  const action=loadQueue.then(operation).finally(()=>{queued--;});
  loadQueue=action.catch(()=>{});
  return action;
}
function resetWorker(expected:Worker,error:Error){
  if(worker!==expected)return;
  worker=null;loadedKey=null;loadedPivot=undefined;generation++;
  expected.terminate();
  for(const item of pendingRequests.values()){clearTimeout(item.timer);item.reject(error);}
  pendingRequests.clear();
}
function getWorker():Worker{
  if(worker)return worker;
  const current=new Worker(new URL("./translationWorker.ts",import.meta.url),{type:"module"});
  worker=current;generation++;
  current.onmessage=(event:MessageEvent)=>{
    if(worker!==current)return;
    const {id,ok,error,...rest}=event.data??{};
    const pending=pendingRequests.get(id);
    if(!pending)return;
    pendingRequests.delete(id);clearTimeout(pending.timer);
    if(ok===true)pending.resolve(rest);else pending.reject(Error(typeof error==="string"?error:"Translation worker returned an invalid response."));
  };
  current.onerror=(event:ErrorEvent)=>resetWorker(current,Error(event.message||t("translation.workerCrashed")));
  current.onmessageerror=()=>resetWorker(current,Error("Translation worker response could not be decoded."));
  return current;
}
function callWorker(message:Record<string,unknown>,timeout=120000,transfer:Transferable[]=[],signal?:AbortSignal):Promise<any>{
  if(signal?.aborted)return Promise.reject(Error("Translation cancelled."));
  if(pendingRequests.size>=8)return Promise.reject(Error("Translation worker queue is full."));
  return new Promise((resolve,reject)=>{
    let current:Worker;
    try{current=getWorker();}catch(error){reject(error);return;}
    const id=nextRequestId++;
    const timer=setTimeout(()=>resetWorker(current,Error("Translation worker timed out.")),timeout);
    const abort=()=>resetWorker(current,Error("Translation cancelled."));
    const cleanup=()=>signal?.removeEventListener("abort",abort);
    pendingRequests.set(id,{resolve:value=>{cleanup();resolve(value);},reject:error=>{cleanup();reject(error);},timer});
    signal?.addEventListener("abort",abort,{once:true});
    try{current.postMessage({...message,id},transfer);}
    catch(error){resetWorker(current,Error(String(error)));}
  });
}
export class TranslationEngine {
  private key:string|null=null;
  private source:string|null=null;
  private target:string|null=null;
  private pivot:string|undefined;
  isLoaded():boolean{return !!this.key&&worker!==null&&loadedKey===this.key;}
  async load(src:string,trg:string,onProgress?:(name:string,done:number,total?:number)=>void,signal?:AbortSignal):Promise<void>{
    // Serialize model loads and inference together. Only one language-pair
    // pipeline resides in the worker; a different pair replaces it.
    await enqueue(()=>this.loadInner(src,trg,onProgress,signal));
  }
  private async loadInner(src:string,trg:string,onProgress?:(name:string,done:number,total?:number)=>void,signal?:AbortSignal):Promise<void>{
    throwIfTranslationCancelled(signal);
    const key=`${src}-${trg}`;
    if(worker&&loadedKey===key){this.key=key;this.source=src;this.target=trg;this.pivot=loadedPivot;return;}
    // Release the old pipeline before allocating a different one.
    if(worker)resetWorker(worker,Error("Translation model replaced."));
    const cached=await getManifest(src,trg);
    throwIfTranslationCancelled(signal);
    const prepare=async(body:string,offlineOnly:boolean)=>{
      const route=resolveRoute(body,src,trg),records=parseRecords(body);
      const legs:[string,string][]=route.kind==="pivot"?[[route.src!,route.pivot!],[route.pivot!,route.trg!]]:[[route.src!,route.trg!]];
      const budget=new PipelineBudget();
      const models:Array<{model:Uint8Array;srcVocab:Uint8Array;trgVocab:Uint8Array;lex?:Uint8Array}>=[];
      for(const [legSrc,legTrg] of legs)models.push(await ensureModel(records,legSrc,legTrg,budget,offlineOnly,onProgress,signal));
      return {route,models};
    };
    let manifest:CachedManifest|undefined,prepared:Awaited<ReturnType<typeof prepare>>|undefined;
    if(cached&&Date.now()-cached.fetchedAt<MANIFEST_TTL){
      try{prepared=await prepare(cached.body,true);manifest=cached;}catch{throwIfTranslationCancelled(signal);/* Missing or corrupted artifact requires a fresh review. */}
    }
    if(!prepared){
      let fresh:CachedManifest|undefined;
      try{fresh=reviewedManifest({body:await fetchRecords(signal),fetchedAt:Date.now()},src,trg);}catch{throwIfTranslationCancelled(signal);/* Offline use must verify every cached artifact below. */}
      if(fresh){prepared=await prepare(fresh.body,false);manifest=fresh;}
      else if(cached){prepared=await prepare(cached.body,true);manifest=cached;}
      else throw Error("No validated translation model manifest is available.");
    }
    const {route,models}=prepared;
    const buffers=new Set<ArrayBuffer>();
    for(const leg of models)for(const bytes of [leg.model,leg.srcVocab,leg.trgVocab,leg.lex]){
      if(bytes?.buffer instanceof ArrayBuffer)buffers.add(bytes.buffer);
    }
    throwIfTranslationCancelled(signal);
    await callWorker({type:"load",key,legs:models},180000,[...buffers],signal);
    throwIfTranslationCancelled(signal);
    loadedKey=key;this.key=key;this.source=src;this.target=trg;
    loadedPivot=route.kind==="pivot"?route.pivot:undefined;
    this.pivot=loadedPivot;
    if(manifest)await rememberManifest(manifest);
    throwIfTranslationCancelled(signal);
  }
  async translate(text:string,signal?:AbortSignal):Promise<string>{
    throwIfTranslationCancelled(signal);
    if(!this.source||!this.target)throw Error(t("translation.notLoaded"));
    if(text.length>200000)throw Error("Release notes exceed translation size budget.");
    const src=this.source,trg=this.target;
    return enqueue(async()=>{
      throwIfTranslationCancelled(signal);
      if(!this.isLoaded()||this.source!==src||this.target!==trg)await this.loadInner(src,trg,undefined,signal);
      const currentGeneration=generation;
      const {text:translated}=await callWorker({type:"translate",key:this.key,text},120000,[],signal);
      throwIfTranslationCancelled(signal);
      if(generation!==currentGeneration||typeof translated!=="string")throw Error("Translation worker state changed.");
      return translated;
    });
  }

  getPivot(): string | undefined {
    return this.pivot;
  }
}

export { cleanTranslationText } from "./translationMetadata.ts";

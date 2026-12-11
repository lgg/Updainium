import { t } from "./i18n.ts";

const PROD_ENDPOINT = "https://firefox.settings.services.mozilla.com";
const COLLECTION = "translations-models-v2";
const CDN_ROOT = "https://firefox-settings-attachments.cdn.mozilla.net";
const SUPPORTED_MAJOR = 3;

const DB_NAME = "updainium-translation-models";
const DB_VERSION = 2;
const STORE_NAME = "files";

const MAX_RECORD_BYTES=4*1024*1024;
const MAX_MODEL_BYTES=256*1024*1024;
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
async function getCachedFile(key:string):Promise<Uint8Array|null>{
  try{const bytes:unknown=await cacheTransaction("readonly",store=>store.get(key));return bytes instanceof Uint8Array&&bytes.byteLength<=MAX_MODEL_BYTES?bytes:null;}
  catch{return null;}
}
async function setCachedFile(key:string,data:Uint8Array):Promise<void>{
  try{await cacheTransaction("readwrite",store=>store.put(data,key));}catch{/* Cache failure must not block translation. */}
}
export async function fetchRecords():Promise<string>{
  const url=`${PROD_ENDPOINT}/v1/buckets/main/collections/${COLLECTION}/records`;
  const controller=new AbortController();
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
  }finally{clearTimeout(timer);}
}
type ModelRecord={name:string;fileType:string;sourceLanguage:string;targetLanguage:string;version:string;architecture:string|null;decompressedHash:string|null;compressedHash:string|null;location:string};
function sha256(value:unknown):string|null{return typeof value==="string"&&/^[a-f0-9]{64}$/i.test(value)?value.toLowerCase():null;}
export function parseRecords(body:string):ModelRecord[]{
  if(body.length>MAX_RECORD_BYTES)throw Error("Translation metadata exceeds size budget.");
  const data=JSON.parse(body);
  const records=data?.data??data;
  if(!Array.isArray(records)||records.length>10000)throw Error("Invalid translation model inventory.");
  const result:ModelRecord[]=[];
  for(const r of records){
    if(!r||typeof r!=="object")continue;
    const location=r.attachment?.location??r.location;
    const plain=sha256(r.decompressedHash),compressed=sha256(r.attachment?.hash);
    if(typeof r.name!=="string"||!r.name||r.name.length>512||typeof r.fileType!=="string"||
       !["model","vocab","srcvocab","trgvocab","lex"].includes(r.fileType)||
       typeof r.sourceLanguage!=="string"||typeof r.targetLanguage!=="string"||
       !/^[a-z]{2,3}(?:-[a-zA-Z0-9]{2,8})*$/.test(r.sourceLanguage)||! /^[a-z]{2,3}(?:-[a-zA-Z0-9]{2,8})*$/.test(r.targetLanguage)||
       typeof r.version!=="string"||!/^\d+(?:\.\d+){1,5}$/.test(r.version)||
       typeof location!=="string"||location.length>2048||! /^[A-Za-z0-9_.\/-]+$/.test(location)||location.split("/").some(part=>!part||part==="."||part==="..")||(!plain&&!compressed))continue;
    if(Number(r.version.split(".")[0])!==SUPPORTED_MAJOR)continue;
    result.push({name:r.name,fileType:r.fileType,sourceLanguage:r.sourceLanguage,targetLanguage:r.targetLanguage,version:r.version,
      architecture:typeof r.architecture==="string"?r.architecture:null,decompressedHash:plain,compressedHash:compressed,location});
  }
  return result;
}

export function resolveRoute(body: string, src: string, trg: string): { kind: string; src?: string; trg?: string; pivot?: string } {
  const records = parseRecords(body);
  const hasDirect = records.some(r => r.fileType === "model" && r.sourceLanguage === src && r.targetLanguage === trg);
  if (hasDirect) {
    return { kind: "direct", src, trg };
  }
  const hasLeg1 = records.some(r => r.fileType === "model" && r.sourceLanguage === src && r.targetLanguage === "en");
  const hasLeg2 = records.some(r => r.fileType === "model" && r.sourceLanguage === "en" && r.targetLanguage === trg);
  if (hasLeg1 && hasLeg2 && src !== "en" && trg !== "en") {
    return { kind: "pivot", src, trg, pivot: "en" };
  }
  throw new Error(`No route found for ${src} -> ${trg}`);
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

async function downloadAndDecompressModel(url:string,expectedHash:string|null,expectedCompressedHash:string|null):Promise<Uint8Array>{
  const {invoke}=await import("@tauri-apps/api/core");
  // Tauri command argument names are camelCase.
  const bytes=await invoke<ArrayBuffer>("download_and_decompress_model",{url,expectedHash,expectedCompressedHash});
  const result=new Uint8Array(bytes);
  if(!result.length||result.byteLength>MAX_MODEL_BYTES)throw Error("Invalid translation model size.");
  return result;
}

async function sha256Hex(data: Uint8Array): Promise<string> {
  const hash = await crypto.subtle.digest("SHA-256", data as BufferSource);
  return Array.from(new Uint8Array(hash)).map(b => b.toString(16).padStart(2, "0")).join("");
}

async function ensureFile(record:ModelRecord,onProgress?:(done:number,total?:number)=>void):Promise<Uint8Array>{
  const cacheKey=`${record.sourceLanguage}-${record.targetLanguage}/${record.version}/${record.name}/${record.decompressedHash??record.compressedHash}`;
  if(record.decompressedHash){
    const cached=await getCachedFile(cacheKey);
    if(cached&&await sha256Hex(cached)===record.decompressedHash)return cached;
  }
  onProgress?.(0);
  const bytes=await downloadAndDecompressModel(cdnUrl(record.location),record.decompressedHash,record.compressedHash);
  if(record.decompressedHash){
    if(await sha256Hex(bytes)!==record.decompressedHash)throw Error("Translation model checksum mismatch.");
    await setCachedFile(cacheKey,bytes);
  }
  onProgress?.(bytes.byteLength,bytes.byteLength);
  return bytes;
}

async function ensureModel(
  records: ModelRecord[],
  src: string,
  trg: string,
  onProgress?: (name: string, done: number, total?: number) => void,
): Promise<{ model: Uint8Array; srcVocab: Uint8Array; trgVocab: Uint8Array; lex?: Uint8Array }> {
  const modelRecord = pick(records, "model", src, trg);
  if (!modelRecord) throw new Error(`no model for ${src}-${trg}`);

  const modelBytes = await ensureFile(modelRecord, (done, total) => onProgress?.(modelRecord.name, done, total));

  let srcVocab: Uint8Array;
  let trgVocab: Uint8Array;
  const shared = pick(records, "vocab", src, trg);
  if (shared) {
    const vocabBytes = await ensureFile(shared, (done, total) => onProgress?.(shared.name, done, total));
    srcVocab = vocabBytes;
    trgVocab = vocabBytes;
  } else {
    const sv = pick(records, "srcvocab", src, trg);
    if (!sv) throw new Error(`no vocab/srcvocab for ${src}-${trg}`);
    const tv = pick(records, "trgvocab", src, trg);
    if (!tv) throw new Error(`no trgvocab for ${src}-${trg}`);
    srcVocab = await ensureFile(sv, (done, total) => onProgress?.(sv.name, done, total));
    trgVocab = await ensureFile(tv, (done, total) => onProgress?.(tv.name, done, total));
  }

  const lexRecord = pick(records, "lex", src, trg);
  const lex = lexRecord ? await ensureFile(lexRecord, (done, total) => onProgress?.(lexRecord.name, done, total)) : undefined;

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
function callWorker(message:Record<string,unknown>,timeout=120000):Promise<any>{
  if(pendingRequests.size>=8)return Promise.reject(Error("Translation worker queue is full."));
  return new Promise((resolve,reject)=>{
    let current:Worker;
    try{current=getWorker();}catch(error){reject(error);return;}
    const id=nextRequestId++;
    const timer=setTimeout(()=>resetWorker(current,Error("Translation worker timed out.")),timeout);
    pendingRequests.set(id,{resolve,reject,timer});
    try{current.postMessage({...message,id});}
    catch(error){resetWorker(current,Error(String(error)));}
  });
}
export class TranslationEngine {
  private key:string|null=null;
  private source:string|null=null;
  private target:string|null=null;
  private pivot:string|undefined;
  isLoaded():boolean{return !!this.key&&worker!==null&&loadedKey===this.key;}
  async load(src:string,trg:string,onProgress?:(name:string,done:number,total?:number)=>void):Promise<void>{
    // Serialize model loads and inference together. Only one language-pair
    // pipeline resides in the worker; a different pair replaces it.
    const action=loadQueue.then(()=>this.loadInner(src,trg,onProgress));
    loadQueue=action.catch(()=>{});
    await action;
  }
  private async loadInner(src:string,trg:string,onProgress?:(name:string,done:number,total?:number)=>void):Promise<void>{
    const key=`${src}-${trg}`;
    if(worker&&loadedKey===key){this.key=key;this.source=src;this.target=trg;this.pivot=loadedPivot;return;}
    const body=await fetchRecords();
    const route=resolveRoute(body,src,trg),records=parseRecords(body);
    const legs:[string,string][]=route.kind==="pivot"?[[route.src!,route.pivot!],[route.pivot!,route.trg!]]:[[route.src!,route.trg!]];
    const models:Array<{model:Uint8Array;srcVocab:Uint8Array;trgVocab:Uint8Array;lex?:Uint8Array}>=[];
    for(const [legSrc,legTrg] of legs)models.push(await ensureModel(records,legSrc,legTrg,onProgress));
    // Replace the old worker to reclaim its WASM linear memory, which cannot
    // shrink even when Translator.free() releases individual allocations.
    if(worker)resetWorker(worker,Error("Translation model replaced."));
    await callWorker({type:"load",key,legs:models},180000);
    loadedKey=key;this.key=key;this.source=src;this.target=trg;
    loadedPivot=route.kind==="pivot"?route.pivot:undefined;
    this.pivot=loadedPivot;
  }
  async translate(text:string):Promise<string>{
    if(!this.source||!this.target)throw Error(t("translation.notLoaded"));
    if(text.length>200000)throw Error("Release notes exceed translation size budget.");
    const src=this.source,trg=this.target;
    const action=loadQueue.then(async()=>{
      if(!this.isLoaded())await this.loadInner(src,trg);
      const currentGeneration=generation;
      const {text:translated}=await callWorker({type:"translate",key:this.key,text});
      if(generation!==currentGeneration||typeof translated!=="string")throw Error("Translation worker state changed.");
      return translated;
    });
    loadQueue=action.catch(()=>{});
    return action;
  }

  getPivot(): string | undefined {
    return this.pivot;
  }
}

/**
 * Limpia secuencias de byte-fallback que el modelo emite cuando no conoce un
 * carácter (ej. emojis). Cada `<0xHH>` es un byte UTF-8, así que las secuencias
 * consecutivas se decodifican juntas: `<0xF0><0x9F><0x96><0xA4>` → 🖤.
 * Decodificar cada byte por separado produciría mojibake (ð¤).
 */
export function cleanTranslationText(text: string): string {
  return text.replace(/(?:<0x[0-9a-fA-F]{2}>)+/g, (run) => {
    const bytes = Array.from(run.matchAll(/<0x([0-9a-fA-F]{2})>/g), (m) => parseInt(m[1], 16));
    return new TextDecoder("utf-8").decode(new Uint8Array(bytes));
  });
}

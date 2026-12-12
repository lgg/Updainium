export const MAX_RECORD_BYTES=4*1024*1024;
const SUPPORTED_MAJOR=3;
export type ModelRecord={name:string;fileType:string;sourceLanguage:string;targetLanguage:string;version:string;architecture:string|null;decompressedHash:string|null;compressedHash:string|null;location:string};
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

import { init, Translator } from "./fxtranslateWasm.js";
import { cleanTranslationText } from "./translationMetadata.ts";

type ModelLeg = { model: Uint8Array; srcVocab: Uint8Array; trgVocab: Uint8Array; lex?: Uint8Array };
type WorkerRequest =
  | { type: "load"; id: number; key: string; legs: ModelLeg[] }
  | { type: "translate"; id: number; key: string; text: string };

const pipelines = new Map<string, InstanceType<typeof Translator>[]>();
let wasmReady: Promise<unknown> | null = null;

function ensureWasm(): Promise<unknown> {
  wasmReady ??= init("/wasm/fxtranslate_wasm_bg.wasm");
  return wasmReady;
}

self.onmessage = async (event: MessageEvent<WorkerRequest>) => {
  const request = event.data;
  try {
    await ensureWasm();
    if (request.type === "load") {
      if (!pipelines.has(request.key)) {
        if(request.legs.length<1||request.legs.length>2||pipelines.size)throw Error("Invalid translation pipeline request.");
        const translators:InstanceType<typeof Translator>[]=[];
        try{
          for(const leg of request.legs)translators.push(new Translator(leg.model,leg.srcVocab,leg.trgVocab,leg.lex));
          pipelines.set(request.key,translators);
        }catch(error){for(const translator of translators)translator.free();throw error;}
      }
      self.postMessage({ id: request.id, ok: true });
      return;
    }
    const translators = pipelines.get(request.key);
    if (!translators) throw new Error(`Translator not loaded: ${request.key}`);
    let text = request.text;
    for (const translator of translators) text = translator.translate_long(text);
    self.postMessage({ id: request.id, ok: true, text: cleanTranslationText(text) });
  } catch (error) {
    self.postMessage({
      id: request.id,
      ok: false,
      error: error instanceof Error ? error.message : String(error),
    });
  }
};

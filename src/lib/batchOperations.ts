import {validSourceId} from "./sourceId.ts";
import {notifyObserver} from "./progressObservers.ts";
export type BatchOperationResult = { sourceId: string; ok: boolean; error?: string; skipped?: boolean; skipReason?: string };
export type BatchProgress = { completed: number; total: number; status: "completed" | "failed" | "skipped" };
export type BatchOperationSummary = { total: number; completed: number; failed: number; skipped: number; results: BatchOperationResult[] };

export async function runBatchOperation(ids: Iterable<string>, operation: (id: string) => Promise<BatchOperationResult>, onProgress?: (progress: BatchProgress) => void): Promise<BatchOperationSummary> {
  const unique=new Set<string>();let count=0;
  for(const id of ids){
    if(++count>10000||!validSourceId(id))throw Error("Invalid batch selection.");
    unique.add(id);
    if(unique.size>1000)throw Error("Batch selection exceeds the catalog limit.");
  }
  const targets=[...unique];
  const results: BatchOperationResult[] = [];
  let completed=0, failed=0, skipped=0;
  for (const id of targets) {
    let result: BatchOperationResult;
    try {
      result = await operation(id);
      if (result.sourceId !== id) throw new Error("Batch result belongs to a different source.");
      if(typeof result.ok!=="boolean"||result.skipped!==undefined&&typeof result.skipped!=="boolean")throw Error("Invalid batch operation result.");
      result={...result};
    } catch (error) {
      result = {sourceId:id, ok:false, error:error instanceof Error ? error.message : String(error)};
    }
    results.push(result);
    const status = result.skipped ? "skipped" : result.ok ? "completed" : "failed";
    if (status==="skipped") skipped++;
    else if (status==="completed") completed++;
    else failed++;
    notifyObserver(onProgress,{completed:results.length,total:targets.length,status});
  }
  return {total:targets.length,completed,failed,skipped,results};
}

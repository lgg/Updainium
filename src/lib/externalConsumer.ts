import type {ExternalAction,PendingAction} from "./externalActions.ts";
type Handler=(action:ExternalAction)=>Promise<boolean>;
const controls=new Set<ExternalAction["kind"]>(["queue-review","queue-pause","queue-resume","queue-cancel","queue-skip"]);
export function createExternalConsumer(deps: {
  peek: () => Promise<PendingAction | null>;
  ack: (id: number) => Promise<void>;
  dispatch: Handler;
  onError: (error: unknown) => void;
}) {
  let running: Promise<void> | undefined;
  let requested = false;
  let stopped = false;
  // Only the unacknowledged head of each FIFO lane can have been handled.
  const handled=new Map<"control"|"normal",number>();
  async function drain(): Promise<void> {
    while (requested && !stopped) {
      requested = false;
      try {
        while (!stopped) {
          const pending = await deps.peek();
          if (!pending || stopped) break;
          const lane=controls.has(pending.action.kind)?"control":"normal";
          if (handled.get(lane) !== pending.deliveryId) {
            if (!(await deps.dispatch({...pending.action,...(pending.fromTray===true?{fromTray:true}:{})}))) break;
            handled.set(lane,pending.deliveryId);
          }
          await deps.ack(pending.deliveryId);
          handled.delete(lane);
        }
      } catch (error) {
        // A wake received during a failed IPC must survive the error.
        deps.onError(error);
      }
    }
  }
  function wake(): Promise<void> {
    if (stopped) return Promise.resolve();
    requested = true;
    if (!running) {
      running = Promise.resolve().then(drain).finally(() => {
        running = undefined;
        if (requested && !stopped) void wake();
      });
    }
    return running;
  }
  return { wake, stop: () => { stopped = true; } };
}


export type ExternalLane="control"|"normal";
// Each lane has its own single-flight drain and acknowledgment fence. A
// long-running normal mutation cannot hold the control lane's IPC consumer.
export function createLaneExternalConsumer(deps:{
 peek:(lane:ExternalLane)=>Promise<PendingAction|null>;
 ack:(id:number)=>Promise<void>;
 dispatch:Handler;
 dispatchControl:Handler;
 onError:(error:unknown)=>void;
}){
 const normal=createExternalConsumer({peek:()=>deps.peek("normal"),dispatch:deps.dispatch,onError:deps.onError,
   ack:async id=>{await deps.ack(id);void control.wake();}});
 const control=createExternalConsumer({peek:()=>deps.peek("control"),dispatch:deps.dispatchControl,onError:deps.onError,
   ack:async id=>{await deps.ack(id);void normal.wake();}});
 return {wake:()=>Promise.all([control.wake(),normal.wake()]).then(()=>{}),stop:()=>{normal.stop();control.stop();}};
}

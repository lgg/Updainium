import test from "node:test";
import assert from "node:assert/strict";
import {createExternalConsumer} from "../src/lib/externalConsumer.ts";
const item=(deliveryId,kind)=>({deliveryId,action:{kind,payload:null}});
const fixture=()=>{const normal=[],control=[];return {normal,control,peek:async()=>control[0]??normal[0]??null,ack:async id=>{const lane=control[0]?.deliveryId===id?control:normal;assert.equal(lane[0]?.deliveryId,id);lane.shift();}};};
test("queue resume bypasses a blocked ordinary request without reordering normal delivery",async()=>{
 const q=fixture();q.normal.push(item(1,"add"),item(2,"review"));
 let paused=true;const delivered=[];
 const consumer=createExternalConsumer({peek:q.peek,ack:q.ack,dispatch:async a=>{
  if(a.kind==="queue-resume")paused=false;
  else if(paused)return false;
  delivered.push(a.kind);return true;
 },onError:assert.fail});
 await consumer.wake();assert.deepEqual(delivered,[]);
 q.control.push(item(3,"queue-resume"));await consumer.wake();
 assert.deepEqual(delivered,["queue-resume","add","review"]);assert.equal(q.normal.length+q.control.length,0);
});
test("failed acknowledgement of an ordinary mutation remains deduplicated after a priority control",async()=>{
 const q=fixture();q.normal.push(item(1,"remove"),item(2,"review"));
 let fail=true;const delivered=[];let errors=0;
 const consumer=createExternalConsumer({peek:q.peek,ack:async id=>{if(fail){fail=false;throw Error("ack");}await q.ack(id);},
 dispatch:async a=>{delivered.push(a.kind);return true;},onError:()=>errors++});
 await consumer.wake();assert.equal(errors,1);q.control.push(item(3,"queue-review"));await consumer.wake();
 assert.deepEqual(delivered,["remove","queue-review","review"]);assert.equal(q.normal.length+q.control.length,0);
});
test("lost acknowledgement response does not suppress the next command in the same lane",async()=>{
 const q=fixture();q.normal.push(item(1,"remove"),item(2,"review"));let fail=true;let count=0;
 const consumer=createExternalConsumer({peek:q.peek,ack:async id=>{await q.ack(id);if(fail){fail=false;throw Error("response lost");}},dispatch:async()=>{count++;return true;},onError:()=>{}});
 await consumer.wake();await consumer.wake();assert.equal(count,2);assert.equal(q.normal.length,0);
});

test("a priority wake during a failed acknowledgement is not lost",async()=>{
 const q=fixture();q.normal.push(item(1,"remove"),item(2,"review"));
 let rejectAck,ackStarted;const started=new Promise(resolve=>ackStarted=resolve);
 let first=true,errors=0;const delivered=[];
 const consumer=createExternalConsumer({peek:q.peek,ack:async id=>{
  if(first){first=false;await new Promise((_,reject)=>{rejectAck=reject;ackStarted();});}
  await q.ack(id);
 },dispatch:async a=>{delivered.push(a.kind);return true;},onError:()=>errors++});
 const initial=consumer.wake();await started;
 q.control.push(item(3,"queue-cancel"));const wake=consumer.wake();
 rejectAck(Error("ack unavailable"));await Promise.all([initial,wake]);
 assert.equal(errors,1);assert.deepEqual(delivered,["remove","queue-cancel","review"]);
 assert.equal(q.normal.length+q.control.length,0);
});

import {createLaneExternalConsumer} from "../src/lib/externalConsumer.ts";
test("control delivery proceeds during an unresolved ordinary dispatch",async()=>{
 const q=fixture();q.normal.push(item(1,"add"),item(2,"review"));
 let begin,release,controlDone;
 const began=new Promise(resolve=>begin=resolve),finished=new Promise(resolve=>release=resolve),controlled=new Promise(resolve=>controlDone=resolve);
 const order=[];
 const consumer=createLaneExternalConsumer({peek:async lane=>(lane==="control"?q.control:q.normal)[0]??null,
 ack:async id=>{await q.ack(id);if(id===3)controlDone();},
 dispatch:async a=>{if(a.kind==="add"){begin();await finished;}order.push(a.kind);return true;},
 dispatchControl:async a=>{order.push(a.kind);return true;},onError:assert.fail});
 const initial=consumer.wake();await began;
 q.control.push(item(3,"queue-cancel"));const wake=consumer.wake();
 await controlled;assert.deepEqual(order,["queue-cancel"]);assert.equal(q.normal[0].deliveryId,1);
 release();await Promise.all([initial,wake]);assert.deepEqual(order,["queue-cancel","add","review"]);
 consumer.stop();
});

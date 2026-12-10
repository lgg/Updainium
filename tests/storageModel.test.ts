import {test} from "node:test";import assert from "node:assert/strict";import {storageTotals,storageBytes} from "../src/lib/storageModel.ts";
test("logical sizes stay distinct by volume, preserve partial and unknown entries",()=>{const result=storageTotals([{sourceId:"a",name:"A",volume:"C:",managed:{bytes:100,files:1,complete:true},rollback:{bytes:20,files:1,complete:true}},{sourceId:"b",name:"B",volume:"C:",managed:{bytes:40,files:2,complete:false}},{sourceId:"c",name:"C"},{sourceId:"d",name:"D",volume:"D:",managed:{bytes:5,files:1,complete:true},rollback:{bytes:0,files:0,complete:true}}]);assert.deepEqual(result,{volumes:[{volume:"C:",managed:140,rollback:20,nativeMeasured:0,nativeEstimated:0,partial:true},{volume:"D:",managed:5,rollback:0,nativeMeasured:0,nativeEstimated:0,partial:false}],unknown:1,unassigned:0});assert.equal(storageBytes(1024),"1.0 KiB");});

test("native measured and estimated sizes stay separate from managed totals and unassigned sizes",()=>{
 const r=storageTotals([
 {sourceId:"m",name:"Managed",volume:"C:",managed:{bytes:100,files:1,complete:true},rollback:{bytes:50,files:1,complete:true}},
 {sourceId:"n",name:"Native",volume:"C:",nativeEstimatedBytes:120},
 {sourceId:"u",name:"Unassigned",nativeEstimatedBytes:500},
 {sourceId:"x",name:"Unknown"},
 {sourceId:"b",name:"Bundle",volume:"device 3",nativeMeasured:{bytes:80,files:4,complete:false}},
 ]);
 assert.deepEqual(r.volumes,[{volume:"C:",managed:100,rollback:50,nativeMeasured:0,nativeEstimated:120,partial:false},{volume:"device 3",managed:0,rollback:0,nativeMeasured:80,nativeEstimated:0,partial:true}]);
 assert.equal(r.unknown,1);assert.equal(r.unassigned,1);
});

import {test} from "node:test";import assert from "node:assert/strict";import {storageTotals,storageBytes,cacheTotalBytes,cachePage,reviewedCacheSelection,type CachePreview} from "../src/lib/storageModel.ts";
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

test("cache totals do not double count referenced or reclaimable subsets",()=>{
 const usage={completedBytes:100,referencedBytes:40,resumableBytes:20,interruptedBytes:10,reclaimableBytes:60,metadataBytes:5,unknownBytes:3,knownFiles:3,unknownFiles:1};
 assert.equal(cacheTotalBytes(usage),138);
});
test("cache filtering and pagination preserve reviewed selection across pages",()=>{
 const entries=Array.from({length:203},(_,i)=>({fileName:"asset-"+i,bytes:i,revision:"a".repeat(64)}));
 const preview:CachePreview={entries,protectedBytes:0,complete:true,usage:{completedBytes:0,referencedBytes:0,resumableBytes:0,interruptedBytes:0,reclaimableBytes:0,metadataBytes:0,unknownBytes:0,knownFiles:203,unknownFiles:0}};
 assert.equal(cachePage(entries,"",99).entries.length,3);
 assert.equal(cachePage(entries,"asset-202",3).current,1);
 const selected=reviewedCacheSelection(preview,["asset-1","asset-202"]);
 assert.equal(selected.length,2);entries[1].bytes=999;assert.equal(selected[0].bytes,1);
 for(const bad of [[],["asset-1","asset-1"],["missing"]])assert.throws(()=>reviewedCacheSelection(preview,bad));
 assert.throws(()=>reviewedCacheSelection({...preview,complete:false},["asset-1"]));
 assert.throws(()=>reviewedCacheSelection({...preview,entries:[...entries,entries[1]]},["asset-1"]));
});

test("rollback-only measurements remain visible and invalid sizes cannot poison other totals",()=>{
 const r=storageTotals([{sourceId:"a",name:"Rollback",volume:"C:",rollback:{bytes:20,files:1,complete:true}},{sourceId:"b",name:"Bad",volume:"C:",nativeEstimatedBytes:-1},{sourceId:"c",name:"Mixed",volume:"C:",managed:{bytes:40,files:1,complete:true},rollback:{bytes:NaN,files:1,complete:false}}]);
 assert.equal(r.unknown,1);assert.deepEqual(r.volumes,[{volume:"C:",managed:40,rollback:20,nativeMeasured:0,nativeEstimated:0,partial:true}]);
 assert.equal(storageBytes(cacheTotalBytes({completedBytes:-1,resumableBytes:0,interruptedBytes:0,metadataBytes:0,unknownBytes:0,referencedBytes:0,reclaimableBytes:0,knownFiles:0,unknownFiles:0})),"—");
});
test("invalid cache review metadata and pagination are bounded",()=>{
 const candidate={fileName:"asset-1",bytes:1,revision:"a".repeat(64)};
 const preview:CachePreview={entries:[candidate],complete:true,protectedBytes:0,usage:{completedBytes:1,referencedBytes:0,resumableBytes:0,interruptedBytes:0,reclaimableBytes:1,metadataBytes:0,unknownBytes:0,knownFiles:1,unknownFiles:0}};
 for(const entry of [{...candidate,bytes:-1},{...candidate,bytes:NaN},{...candidate,revision:"invalid"},{...candidate,fileName:"../asset"}])assert.throws(()=>reviewedCacheSelection({...preview,entries:[entry]},[entry.fileName]));
 assert.throws(()=>reviewedCacheSelection({...preview,entries:[candidate,{...candidate,fileName:"ASSET-1"}]},["asset-1","ASSET-1"]));
 assert.equal(cachePage([candidate],"",Infinity,0).current,1);
 assert.equal(cachePage([candidate],"",1,0).entries.length,1);
});

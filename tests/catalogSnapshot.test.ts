import {test} from "node:test";
import assert from "node:assert/strict";
import {advanceCatalogBaseline,mergeCatalogSnapshot,snapshotCatalog} from "../src/lib/catalogSnapshot.ts";
import type {TrackedSource} from "../src/lib/catalog.ts";
const app:TrackedSource={id:"app",repo:"a/b",url:"https://github.com/a/b",version:"1",assetName:"",assetUrl:"",checkedAt:"",error:""};
const second={...app,id:"other",url:"https://github.com/a/other"};
test("queued page snapshots cannot resurrect removed entries or delete newer entries",()=>{
 const base=[app],current=[second];
 assert.deepEqual(mergeCatalogSnapshot(base,[app],current),current);
 assert.throws(()=>mergeCatalogSnapshot(base,[{...app,version:"2"}],current),/removed/);
 assert.deepEqual(mergeCatalogSnapshot(base,[],[app,second]),[app,second]);
 assert.deepEqual(mergeCatalogSnapshot(base,[app,{...second,version:"3"}],[app,second]),[app,second]);
});
test("conflicting changes are rejected without overwriting the newer catalog",()=>{
 const latest={...app,updateAuthority:"vendor" as const};
 assert.throws(()=>mergeCatalogSnapshot([app],[{...app,version:"2"}],[latest]),/changed/);
 assert.deepEqual(mergeCatalogSnapshot([app],[app],[latest]),[latest]);
 assert.deepEqual(mergeCatalogSnapshot([app,second],[{...app,version:"2"},second],[app,{...second,version:"3"}]),[{...app,version:"2"},{...second,version:"3"}]);
});
test("sequential own writes and equivalent JSON ordering are accepted",()=>{
 const first={...app,version:"2"};
 assert.deepEqual(mergeCatalogSnapshot([app],[first],[first]),[first]);
 assert.deepEqual(mergeCatalogSnapshot([first],[{...first,pinnedVersion:"2"}],[first]),[{...first,pinnedVersion:"2"}]);
 const {version,...rest}=app;
 const ordered={version,...rest,assetArchitecture:undefined};
 assert.deepEqual(mergeCatalogSnapshot([app],[ordered],[app]),[app]);
 const copy=snapshotCatalog([app]);copy[0].version="changed";assert.equal(app.version,"1");
 assert.throws(()=>mergeCatalogSnapshot([app,app],[app],[app]),/Duplicate/);
});

test("preserving an external change never acknowledges it on a stale page",()=>{
 const latest={...app,updateAuthority:"vendor" as const};
 const base=[app];
 assert.deepEqual(mergeCatalogSnapshot(base,[app],[latest]),[latest]);
 const next=advanceCatalogBaseline(base,[app]);
 assert.throws(()=>mergeCatalogSnapshot(next,[{...app,version:"2"}],[latest]),/changed/);
 assert.deepEqual(advanceCatalogBaseline(base,[app,second]),base);
});

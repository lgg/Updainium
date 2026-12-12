import test from "node:test";
import assert from "node:assert/strict";
import {filterLocalLibrary} from "../src/lib/localLibraryView.ts";
const rows=[
 {id:"local-b",name:"Beta",nativeId:"beta.id",adapter:"windows-registry"},
 {id:"local-a",name:"Alpha",nativeId:"alpha.id",adapter:"steam"},
 {id:"local-c",name:"Alpha",nativeId:"other.id",adapter:"steam"}
];
const base={search:"",name:"",appId:"",systemCategory:"",trackedOnly:false,descending:false};
const groups=row=>["local-observations",row.adapter==="steam"?"origin:steam":"origin:unknown"];
const ids=patch=>filterLocalLibrary(rows,{...base,...patch},groups).map(row=>row.id);
test("local-only library search uses name and native identity without changing source rows",()=>{
 assert.deepEqual(ids({}),["local-a","local-c","local-b"]);
 assert.deepEqual(ids({search:" BETA.ID "}),["local-b"]);
 assert.deepEqual(ids({name:"alpha",appId:"other"}),["local-c"]);
 assert.deepEqual(ids({descending:true}),["local-b","local-a","local-c"]);
 assert.deepEqual(rows.map(row=>row.id),["local-b","local-a","local-c"]);
});
test("local observations remain outside tracked-only actions and unsupported filter states",()=>{
 assert.deepEqual(ids({trackedOnly:true}),[]);
 assert.deepEqual(ids({systemCategory:"manager:winget"}),[]);
 assert.deepEqual(ids({systemCategory:"origin:steam"}),["local-a","local-c"]);
 assert.deepEqual(ids({systemCategory:"local-observations"}),["local-a","local-c","local-b"]);
});

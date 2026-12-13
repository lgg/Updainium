import test from "node:test";
import assert from "node:assert/strict";
import {rebaseCatalogWorkspace,catalogSnapshotMatches} from "../src/lib/catalogSnapshot.ts";
const row=(id,version)=>({id,version,url:"https://github.com/example/"+id});
test("persistent catalog retains independent local observations across imports",()=>{
 const a=row("a","1"),b=row("b","1"),local=row("a","2"),added=row("c","1");
 const result=rebaseCatalogWorkspace([a,b],[local,b],[b,a,added]);
 assert.deepEqual(result.rows,[b,local,added]);assert.deepEqual(result.baseline,[b,a,added]);
 assert.deepEqual(result.invalidated,["c"]);assert.deepEqual(result.conflicts,[]);
});
test("restore wins over conflicting observations and removes stale IDs",()=>{
 const a=row("a","1"),b=row("b","1"),changed=row("a","3");
 const result=rebaseCatalogWorkspace([a,b],[row("a","2"),row("b","2")],[changed]);
 assert.deepEqual(result.rows,[changed]);assert.deepEqual(result.invalidated,["b","a"]);
 assert.deepEqual(result.conflicts,["b","a"]);assert.equal(catalogSnapshotMatches(result.rows,[changed]),true);
});
test("identical acknowledged rows do not invalidate cached evidence",()=>{
 const a=row("a","1"),newA=row("a","2");
 const result=rebaseCatalogWorkspace([a],[newA],[newA]);
 assert.deepEqual(result.invalidated,[]);assert.deepEqual(result.conflicts,[]);
 assert.equal(catalogSnapshotMatches([a],[newA]),false);
});

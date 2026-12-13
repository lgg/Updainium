import test from "node:test";
import assert from "node:assert/strict";
import {readLibrarySort,patchLibrarySort} from "../src/lib/librarySort.ts";
test("sort derives from committed settings and queued patches preserve other fields",()=>{
 const original=readLibrarySort(undefined);assert.deepEqual(original,{sortBy:"name",sortDirection:"asc"});
 const first=patchLibrarySort(original,{sortBy:"author"});
 const second=patchLibrarySort(first,{sortDirection:"desc"});
 assert.deepEqual(second,{sortBy:"author",sortDirection:"desc"});
 assert.deepEqual(original,{sortBy:"name",sortDirection:"asc"});
 assert.deepEqual(readLibrarySort({sortBy:"bad",sortDirection:"bad"}),original);
 assert.throws(()=>patchLibrarySort(first,{sortBy:"bad" as never}));
});

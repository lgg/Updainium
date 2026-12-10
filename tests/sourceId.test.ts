import {test} from "node:test";
import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import {validSourceId} from "../src/lib/sourceId.ts";
test("catalog IDs share the native and frontend syntax and reject inherited object keys",()=>{
 const cases=JSON.parse(readFileSync(new URL("./fixtures/source-ids.json",import.meta.url),"utf8")) as [string,boolean][];
 for(const [id,expected] of cases)assert.equal(validSourceId(id),expected,JSON.stringify(id));
 for(const id of [null,undefined,123,{},[]])assert.equal(validSourceId(id),false);
});

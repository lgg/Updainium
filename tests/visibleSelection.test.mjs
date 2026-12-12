import test from "node:test";
import assert from "node:assert/strict";
import {retainVisibleSelection} from "../src/lib/visibleSelection.ts";
test("filter changes exclude hidden destructive targets without adding newly visible rows",()=>{
  const selected=new Set(["a","b"]);
  assert.deepEqual([...retainVisibleSelection(selected,["b","c"])],["b"]);
  assert.deepEqual([...selected],["a","b"]);
  assert.equal(retainVisibleSelection(selected,[]).size,0);
});

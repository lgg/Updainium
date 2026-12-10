import {test} from "node:test";
import assert from "node:assert/strict";
import {nativeInventoryAdapter} from "./nativeInventoryAdapter.ts";
import contract from "./inventoryContract.json" with {type:"json"};
test("native registration mapping accepts only platform-qualified known sources",()=>{
  assert.equal(nativeInventoryAdapter("windows","Registry64"),"windows-registry");
  assert.equal(nativeInventoryAdapter("windows","rockstar"),"rockstar");
  assert.equal(nativeInventoryAdapter("windows","gog-distribution"),"gog-distribution");
  assert.equal(nativeInventoryAdapter("windows","msix"),"windows-msix");
  assert.equal(nativeInventoryAdapter("macos","bundle"),"macos-bundle");
  assert.equal(nativeInventoryAdapter("linux","desktop-entry"),"linux-desktop");
  for(const [platform,source] of [["linux","msix"],["windows","bundle"],["windows","unknown"],["macos","Default"],["windows","constructor"],["__proto__","Default"]]){
    assert.equal(nativeInventoryAdapter(platform,source),undefined);
  }
  for(const sources of Object.values(contract.nativeSources))for(const adapter of Object.values(sources)){
    assert.equal(Object.hasOwn(contract.adapters,adapter),true);
  }
});

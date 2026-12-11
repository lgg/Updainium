import test from "node:test";
import assert from "node:assert/strict";
import {externalImportUrls} from "../src/lib/externalImport.ts";

const app=(value)=>({kind:"app",payload:JSON.stringify(value)});
const apps=(value)=>({kind:"apps",payload:JSON.stringify(value)});
const url="https://github.com/a/b";

test("legacy import exposes only reviewed HTTPS repository URLs",()=>{
  assert.deepEqual(externalImportUrls(app({url,launchEnvironment:"TOKEN=x",portableDirectory:"C:/app"})),[url]);
  assert.deepEqual(externalImportUrls(apps([{url},{url:"https://gitlab.com/group/subgroup/repo"}])),[url,"https://gitlab.com/group/subgroup/repo"]);
});
test("reject malformed URLs including empty secret delimiters and normalized controls",()=>{
  for(const raw of [url+"?",url+"#",url+"\n",url+"\u0085",url+"/\ud800",url+"/"+"x".repeat(4096),"https://user:token@github.com/a/b","http://github.com/a/b","https://github.com/a"]){
    assert.throws(()=>externalImportUrls(app({url:raw})),JSON.stringify(raw.slice(0,100)));
  }
});
test("reject invalid and oversized batches atomically",()=>{
  for(const value of [[],[{}],[null],[{url},{}],Array.from({length:1001},()=>({url}))])assert.throws(()=>externalImportUrls(apps(value)));
  assert.throws(()=>externalImportUrls(app([{url}])));
  assert.throws(()=>externalImportUrls(app({url,extra:"x".repeat(2*1024*1024)})));
  assert.equal(externalImportUrls(apps(Array.from({length:1000},()=>({url})))).length,1000);
});

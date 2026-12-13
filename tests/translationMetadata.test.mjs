import test from "node:test";
import assert from "node:assert/strict";
import {parseRecords,resolveRoute,MAX_RECORD_BYTES} from "../src/lib/translationMetadata.ts";
const hash="A".repeat(64), compressed="b".repeat(64);
const record=(from="en",to="es")=>({name:"model.intgemm.alphas.bin",fileType:"model",sourceLanguage:from,targetLanguage:to,version:"3.1",attachment:{location:"main-workspace/translations/model.zst",hash:compressed},decompressedHash:hash});
test("translation metadata separates compressed and decompressed SHA-256",()=>{
  const [row]=parseRecords(JSON.stringify({data:[record()]}));
  assert.equal(row.decompressedHash,hash.toLowerCase());assert.equal(row.compressedHash,compressed);
  const input=record();delete input.decompressedHash;
  assert.equal(parseRecords(JSON.stringify([input]))[0].decompressedHash,null);
});
test("untrusted model URLs and unverified metadata are rejected",()=>{
  for(const location of ["https://evil.example/x","../model","a/../model","a/%2e%2e/model","//evil.example/x","a\\model","a?token=secret"]){
    const row=record();row.attachment.location=location;assert.deepEqual(parseRecords(JSON.stringify([row])),[]);
  }
  const row=record();delete row.decompressedHash;delete row.attachment.hash;
  assert.deepEqual(parseRecords(JSON.stringify([row])),[]);
  assert.deepEqual(parseRecords(JSON.stringify([null,1,{}, {...record(),version:"4.0"}])),[]);
});
test("translation routes require verified model records",()=>{
  assert.equal(resolveRoute(JSON.stringify([record()]),"en","es").kind,"direct");
  assert.deepEqual(resolveRoute(JSON.stringify([record("de","en"),record("en","es")]),"de","es"),{kind:"pivot",src:"de",trg:"es",pivot:"en"});
  assert.throws(()=>resolveRoute("[]","de","es"),/No route/);
});
test("invalid or oversized model inventories fail closed",()=>{
  assert.throws(()=>parseRecords("{}"),/inventory/);
  assert.throws(()=>parseRecords(" ".repeat(MAX_RECORD_BYTES+1)),/budget/);
  assert.throws(()=>parseRecords(JSON.stringify(Array(10001).fill(null))),/inventory/);
});

import {reviewedManifest,PipelineBudget,MAX_PIPELINE_BYTES} from "../src/lib/translationBudget.ts";
test("cached manifest must contain valid evidence for the requested language route",()=>{
 const body=JSON.stringify([record()]),now=1000;
 assert.deepEqual(reviewedManifest({body,fetchedAt:999},"en","es",now),{body,fetchedAt:999});
 assert.equal(reviewedManifest({body,fetchedAt:1001},"en","es",now),undefined);
 assert.equal(reviewedManifest({body,fetchedAt:999},"en","fr",now),undefined);
 assert.equal(reviewedManifest({body:"[]",fetchedAt:999},"en","es",now),undefined);
});
test("pipeline budget is shared across both legs and does not permit overflow",()=>{
 const budget=new PipelineBudget();
 budget.consume(MAX_PIPELINE_BYTES-10);
 assert.equal(budget.remaining,10);
 assert.throws(()=>budget.consume(11),/budget/);
 budget.consume(10);assert.equal(budget.remaining,0);
 assert.throws(()=>budget.consume(1),/budget/);
});

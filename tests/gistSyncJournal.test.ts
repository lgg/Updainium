import test from "node:test";
import assert from "node:assert/strict";
import {createHash} from "node:crypto";
import {prepareGistWrite,normalizeGistJournal,parsePendingGistWrite,gistWritePaused,gistRevision,gistDigest} from "../src/lib/gistSyncJournal.ts";
const revision="a".repeat(40);
test("write review binds the exact UTF-8 bytes and remote revision",async()=>{
 const pending=await prepareGistWrite('{"name":"Приложение"}',revision,123);
 assert.equal(pending.contentHash,createHash("sha256").update('{"name":"Приложение"}').digest("hex"));
 assert.deepEqual(parsePendingGistWrite(pending),pending);
 assert.notEqual((await prepareGistWrite('{"name": "Приложение"}',revision,123)).contentHash,pending.contentHash);
 await assert.rejects(prepareGistWrite("{}", "not-a-revision",123));
 await assert.rejects(prepareGistWrite("",revision,123));
 await assert.rejects(prepareGistWrite("{}",revision,NaN));
});
test("interrupted or invalid durable write journals never re-enable scheduled writes",()=>{
 const pending={revision,contentHash:"b".repeat(64),startedAt:123};
 assert.deepEqual(normalizeGistJournal("writing",pending),{status:"writing",pendingWrite:pending});
 assert.deepEqual(normalizeGistJournal("writing",undefined),{status:"review"});
 assert.deepEqual(normalizeGistJournal("synced",pending),{status:"review"});
 assert.deepEqual(normalizeGistJournal("writing",{...pending,startedAt:0}),{status:"review"});
 assert.deepEqual(normalizeGistJournal("synced",undefined),{status:"synced"});
 for(const status of ["writing","review","incoming","conflict"])assert.equal(gistWritePaused(status),true);
 assert.equal(gistWritePaused("synced"),false);
});

test("exact revision and digest validators reject trailing line terminators",()=>{
 assert.equal(gistRevision(revision+"\n"),false);
 assert.equal(gistDigest("b".repeat(64)+"\n"),false);
 assert.equal(parsePendingGistWrite({revision:revision+"\n",contentHash:"b".repeat(64),startedAt:123}),undefined);
});

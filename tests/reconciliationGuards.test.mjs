import test from "node:test";
import assert from "node:assert/strict";
import {startupIdentityKey} from "../src/lib/startupIdentity.ts";
import {requireSyncPrivacy} from "../src/lib/gistSyncPrivacy.ts";

test("startup identity keys fence Windows aliases without collapsing Unix case",()=>{
 assert.equal(startupIdentityKey("windows-tasks","\\Folder\\Task"),startupIdentityKey("windows-tasks","\\folder\\task"));
 assert.notEqual(startupIdentityKey("xdg","App.desktop"),startupIdentityKey("xdg","app.desktop"));
 assert.notEqual(startupIdentityKey("windows-tasks","app"),startupIdentityKey("windows-services","app"));
});
test("private sync observation requires an explicit boolean consent",()=>{
 const privateSources=content=>content==="private";
 assert.doesNotThrow(()=>requireSyncPrivacy(false,"public",privateSources));
 for(const consent of [false,undefined,"true",1])assert.throws(()=>requireSyncPrivacy(consent,"private",privateSources),/separate Gist synchronization consent/);
 assert.doesNotThrow(()=>requireSyncPrivacy(true,"private",privateSources));
});

import test from "node:test";
import assert from "node:assert/strict";
import {validSettingsSnapshot,accessAfterFailedWrite,recoveryAllowed} from "../src/lib/catalogRevision.ts";
const rev="a".repeat(64),next="b".repeat(64);
const snapshot={content:"{}",revision:rev,invalidUtf8:false};
test("native snapshot states distinguish absent, invalid bytes and readable content",()=>{
 for(const value of [snapshot,{content:null,revision:"missing",invalidUtf8:false},{content:null,revision:rev,invalidUtf8:true}])assert.equal(validSettingsSnapshot(value),true);
 for(const value of [null,{},[],{...snapshot,revision:"missing"},{...snapshot,invalidUtf8:true},{...snapshot,content:null},{content:null,revision:"missing",invalidUtf8:true},{...snapshot,revision:"bad"}])assert.equal(validSettingsSnapshot(value),false);
});
test("failed writes may retry only the exact original revision",()=>{
 assert.equal(accessAfterFailedWrite("ready",rev,snapshot),"ready");
 assert.equal(accessAfterFailedWrite("invalid",rev,snapshot),"invalid");
 assert.equal(accessAfterFailedWrite("ready",rev,{...snapshot,revision:next}),"blocked");
 assert.equal(accessAfterFailedWrite("invalid","missing",snapshot),"blocked");
 assert.equal(accessAfterFailedWrite("ready",rev,null),"blocked");
 assert.equal(accessAfterFailedWrite("invalid",undefined,snapshot),"blocked");
 assert.equal(accessAfterFailedWrite("blocked",rev,snapshot),"blocked");
});
test("revision conflict never grants destructive recovery permission",()=>{
 assert.equal(recoveryAllowed("invalid",rev),true);
 assert.equal(recoveryAllowed("invalid","missing"),true);
 for(const state of ["unloaded","ready","blocked"])assert.equal(recoveryAllowed(state,rev),false);
 assert.equal(recoveryAllowed("invalid",undefined),false);
 assert.equal(recoveryAllowed("invalid","invalid"),false);
});

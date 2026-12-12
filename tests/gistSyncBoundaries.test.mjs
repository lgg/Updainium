import test from 'node:test';
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {syncCycle} from '../src/lib/gistSyncCycle.ts';
const revision='a'.repeat(40),nextRevision='b'.repeat(40);
const hash=async value=>createHash('sha256').update(value).digest('hex');
async function scenario(boundary,allowPrivateSources=false){
 let reads=0,uploads=0,journal=0,remote={revision,content:'old'};
 const config={login:'alice',gistId:'abc',interval:'daily',baselineHash:await hash('old'),baselineRevision:revision,allowPrivateSources};
 const result=await syncCycle(config,{active:()=>true,now:()=>1000,account:async()=>({login:'alice'}),local:async()=>++reads>=boundary?'private':'new',snapshot:async()=>remote,hash,privateSources:content=>content==='private',beginWrite:async()=>{journal++},upload:async(content,expected)=>{assert.equal(expected,revision);uploads++;remote={revision:nextRevision,content};return nextRevision;}});
 return {result,uploads,journal};
}
for(const boundary of [2,3])test(`private content appears on local read ${boundary}`,async()=>{
 const {result,uploads,journal}=await scenario(boundary);assert.equal(result.status,boundary===2?'error':'review');assert.match(result.error,/separate Gist synchronization consent/);assert.equal(uploads,0);assert.equal(journal,boundary===2?0:1);
});
test('ordinary verified upload still works',async()=>{const {result,uploads,journal}=await scenario(Infinity);assert.equal(result.status,'synced');assert.equal(result.baselineRevision,nextRevision);assert.equal(uploads,1);assert.equal(journal,1);});
test('explicit private permission does not override changed local projection',async()=>{const {result,uploads}=await scenario(3,true);assert.equal(result.status,'idle');assert.equal(uploads,0);});

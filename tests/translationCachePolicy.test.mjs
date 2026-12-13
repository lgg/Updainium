import test from 'node:test';
import assert from 'node:assert/strict';
import {MAX_CACHED_MODEL_BYTES,MAX_MODEL_CACHE_BYTES,MAX_MODEL_CACHE_ENTRIES,readModelCacheIndex,planModelCacheWrite} from '../src/lib/translationCachePolicy.ts';
const key=n=>n.toString(16).padStart(64,'0');
test('aggregate cache budget evicts oldest complete artifacts',()=>{
 let rows=[];
 for(let i=0;i<3;i++)rows=planModelCacheWrite(rows,key(i),MAX_CACHED_MODEL_BYTES).rows;
 assert.equal(rows.reduce((sum,row)=>sum+row.bytes,0),MAX_MODEL_CACHE_BYTES);
 const next=planModelCacheWrite(rows,key(3),MAX_CACHED_MODEL_BYTES);
 assert.deepEqual(next.evict,[key(0)]);assert.deepEqual(next.rows.map(r=>r.key),[key(1),key(2),key(3)]);
 assert.equal(rows.length,3);
});
test('replacement charges bytes once and entry count stays bounded',()=>{
 let rows=[];for(let i=0;i<MAX_MODEL_CACHE_ENTRIES;i++)rows=planModelCacheWrite(rows,key(i),1).rows;
 const replaced=planModelCacheWrite(rows,key(0),100);assert.deepEqual(replaced.evict,[]);assert.equal(replaced.rows.length,MAX_MODEL_CACHE_ENTRIES);
 const extra=planModelCacheWrite(replaced.rows,key(99),1);assert.deepEqual(extra.evict,[key(1)]);assert.equal(extra.rows.length,MAX_MODEL_CACHE_ENTRIES);
});
test('untrusted indexes, sizes and keys are refused',()=>{
 for(const value of [undefined,{},[{key:'index',bytes:1}],[{key:key(1),bytes:0}],[{key:key(1),bytes:1.5}],[{key:key(1),bytes:MAX_CACHED_MODEL_BYTES+1}],[{key:key(1),bytes:1},{key:key(1),bytes:2}],Array.from({length:4},(_,i)=>({key:key(i),bytes:MAX_CACHED_MODEL_BYTES}))])assert.equal(readModelCacheIndex(value),null);
 assert.deepEqual(readModelCacheIndex([]),[]);assert.throws(()=>planModelCacheWrite([],key(1),0));assert.throws(()=>planModelCacheWrite([], 'index',1));
});

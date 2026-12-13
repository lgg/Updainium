import test from 'node:test';
import assert from 'node:assert/strict';
import {MAX_NOTES_CACHE_UNITS,MAX_NOTES_CACHE_ENTRIES,parseNotesCache,planNotesCacheWrite,readSavedTranslation,saveTranslation,clearSavedTranslations} from '../src/lib/releaseNotesCache.ts';
const entry=(sourceId,version='1',language='ru',size=10)=>({sourceId,version,language,original:'o'.repeat(size),translated:'т'.repeat(size),createdAt:'2026-01-01T00:00:00.000Z'});
function storage(){const map=new Map();return {get length(){return map.size;},key:i=>[...map.keys()][i]??null,getItem:k=>map.get(k)??null,setItem:(k,v)=>map.set(k,v),removeItem:k=>map.delete(k)};}
test('budget includes escaped JSON and evicts old entries without touching current translation',()=>{
 let raw=null;for(let i=0;i<8;i++)raw=planNotesCacheWrite(raw,entry(String(i),'1','ru',199_000));
 assert.ok(raw.length<=MAX_NOTES_CACHE_UNITS);assert.deepEqual(parseNotesCache(raw).map(row=>row.sourceId),['6','7']);
 const escaped={...entry('escaped'),original:'\\'.repeat(200_000),translated:'"'.repeat(200_000)};assert.equal(planNotesCacheWrite(raw,escaped),undefined);
});
test('entry count and exact tuple identity are bounded',()=>{
 let raw=null;for(let i=0;i<40;i++)raw=planNotesCacheWrite(raw,entry(String(i)));
 assert.equal(parseNotesCache(raw).length,MAX_NOTES_CACHE_ENTRIES);assert.equal(parseNotesCache(raw)[0].sourceId,'16');
 const store=storage();assert.equal(saveTranslation(store,entry('a:b','c')),true);assert.equal(saveTranslation(store,entry('a','b:c')),true);
 assert.equal(readSavedTranslation(store,'a:b','c','ru').sourceId,'a:b');assert.equal(readSavedTranslation(store,'a','b:c','ru').sourceId,'a');
});
test('invalid envelopes fail closed and clearing touches only translation cache',()=>{
 for(const raw of ['{broken',JSON.stringify([entry('a'),entry('a')]),'x'.repeat(MAX_NOTES_CACHE_UNITS+1),JSON.stringify([{...entry('a'),createdAt:'bad'}])])assert.deepEqual(parseNotesCache(raw),[]);
 const store=storage();store.setItem('unrelated','keep');store.setItem('updainium.releaseNotes.translation.v2.old','legacy');
 assert.equal(readSavedTranslation(store,'a','1','ru'),undefined);assert.equal(store.getItem('updainium.releaseNotes.translation.v2.old'),null);
 store.setItem('updainium.releaseNotes.translation.v2.old','legacy');assert.equal(saveTranslation(store,entry('a')),true);assert.equal(store.getItem('updainium.releaseNotes.translation.v2.old'),null);assert.equal(store.getItem('unrelated'),'keep');
 assert.equal(clearSavedTranslations(store),1);assert.equal(readSavedTranslation(store,'a','1','ru'),undefined);assert.equal(store.getItem('unrelated'),'keep');
});

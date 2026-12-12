import {test} from "node:test"; import assert from "node:assert/strict";
import {normalizeOrganization,changeCategory,setAppLabels,normalizeLabels} from "./libraryOrganization.ts";
test("category CRUD preserves assignments and independent tags",()=>{let org=normalizeOrganization({},["a"]);org=changeCategory(org,null,"Tools");org=setAppLabels(org,"a",["Tools"],["CLI","cli","local"]);org=changeCategory(org,"Tools","Utilities");assert.deepEqual(org.assignments.a,["Utilities"]);assert.deepEqual(org.tags.a,["CLI","local"]);org=changeCategory(org,"Utilities",null);assert.deepEqual(org.assignments.a,[]);assert.deepEqual(org.tags.a,["CLI","local"]);});
test("normalization rejects unknown assignments, duplicate names and removed apps",()=>{const org=normalizeOrganization({categories:["A","a"],assignments:{a:["A","B"],b:["A"]},tags:{a:["X","x"]}},["a"]);assert.deepEqual(org,{categories:["A"],assignments:{a:["A"]},tags:{a:["X"]}});assert.deepEqual(normalizeLabels(["","bad\nname","  Good "]),["Good"]);assert.throws(()=>changeCategory(org,null,"a"));});

test("category assignment limit is enforced before persistence",()=>{const categories=Array.from({length:31},(_,i)=>"Category "+i);const org=normalizeOrganization({categories},["a"]);assert.throws(()=>setAppLabels(org,"a",categories,[]));const next=setAppLabels(org,"a",categories.slice(0,30),[]);assert.deepEqual(normalizeOrganization(next,["a"]).assignments.a,next.assignments.a);});

import {libraryPreferences,normalizePreferenceIds,matchesLabel,tagOptions,parseTagDraft} from "./libraryOrganization.ts";
test("legacy favorite migration honors an explicitly empty canonical list and prunes missing ids",()=>{
 const sources=[{id:"a",favorite:true},{id:"b",isFavourite:true},{id:"c",favorite:false}];
 assert.deepEqual(libraryPreferences({},sources).favorites,["a","b"]);
 assert.deepEqual(libraryPreferences({favorites:[]},sources).favorites,[]);
 assert.deepEqual(libraryPreferences({favorites:["c","c","missing"],pinned:["a","missing"]},sources),{favorites:["c"],pinned:["a"]});
 assert.deepEqual(normalizePreferenceIds(["a",1,"missing","a"],["a"]),["a"]);
});
test("organization imports retain case-insensitive category and tag identity",()=>{
 const org=normalizeOrganization({categories:["Tools"],assignments:{a:["tools"]},tags:{a:["CLI"],b:["cli","Local"]}},["a","b"]);
 assert.deepEqual(org.assignments.a,["Tools"]);
 assert.deepEqual(tagOptions(org),["CLI","Local"]);
 assert.equal(matchesLabel(org.tags.b,"CLI"),true);
});
test("tag editing rejects overflow or invalid names before persistence",()=>{
 assert.deepEqual(parseTagDraft(" CLI, local, , CLI "),["CLI","local"]);
 assert.throws(()=>parseTagDraft("a".repeat(65)));
 assert.throws(()=>parseTagDraft("bad\nname"));
 assert.throws(()=>parseTagDraft(Array.from({length:31},(_,i)=>"Tag"+i).join(",")));
 assert.equal(parseTagDraft(Array.from({length:30},(_,i)=>String(i).padStart(64,"a")).join(", ")).length,30);
});

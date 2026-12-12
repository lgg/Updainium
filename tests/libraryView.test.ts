import test from "node:test";
import assert from "node:assert/strict";
import {createLibraryScrollState,libraryScreen,createLibraryViewCache} from "../src/lib/libraryView.ts";

test("opening a detail starts at the top and back restores library scroll",()=>{
 const view=createLibraryScrollState();
 view.observe("library",728);
 assert.equal(view.change("details:editor"),0);
 view.observe("details:editor",400);
 assert.equal(view.change("library"),728);
 assert.equal(view.change("details:editor"),0);
});
test("editing an app retains detail position and discards edit position",()=>{
 const view=createLibraryScrollState();
 view.change("details:editor");view.observe("details:editor",250);
 assert.equal(view.change("edit:editor"),0);
 view.observe("edit:editor",125);
 assert.equal(view.change("details:editor"),250);
 assert.equal(view.change("edit:editor"),0);
});
test("stale scroll events and invalid offsets do not overwrite another screen",()=>{
 const view=createLibraryScrollState();
 view.observe("library",100);
 view.change("add");
 view.observe("library",0);view.observe("add",NaN);
 assert.equal(view.change("library"),100);
 assert.equal(view.change("library"),undefined);
 assert.equal(libraryScreen(true,"editor","editor"),"edit:editor");
 assert.equal(libraryScreen(false,null,"editor"),"details:editor");
 assert.equal(libraryScreen(false,null,null),"library");
});

test("library view cache retains filters and list position without sharing mutable state",()=>{
 const cache=createLibraryViewCache();
 assert.equal(cache.read(),null);
 const view={filter:"editor",filterName:"",filterAuthor:"",filterAppId:"Vendor.App",filterSource:"winget",filterCategory:"Tools",filterSystemCategory:"",filterTag:"",filterUpdatedOnly:true,filterNotInstalledOnly:false,filterIntelOnly:false,filterDiscontinued:false,filterCheckFailures:false,filterFavorites:true,filterRecent:false,primaryView:"ignored" as const,scrollTop:480};
 cache.save(view);view.filter="changed";
 const restored=cache.read()!;assert.equal(restored.filter,"editor");assert.equal(restored.filterFavorites,true);assert.equal(restored.primaryView,"ignored");
 restored.scrollTop=0;assert.equal(cache.read()?.scrollTop,480);
 const scroll=createLibraryScrollState(cache.read()?.scrollTop);
 assert.equal(scroll.libraryOffset(),480);assert.equal(scroll.change("details:app"),0);assert.equal(scroll.change("library"),480);
 cache.save({...view,scrollTop:Infinity});assert.equal(cache.read()?.scrollTop,0);
});

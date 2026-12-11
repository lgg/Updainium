import test from "node:test";
import assert from "node:assert/strict";
import {directStatus,type DirectStatusInput} from "../src/lib/libraryStatus.ts";
const base:DirectStatusInput={installed:"4.0.0.9",manual:false,bound:true,checking:false,failed:false,releaseKnown:true,blocked:false,repair:false,update:false,current:true};
test("an unknown or failed native observation never advertises an up-to-date app",()=>{
 assert.equal(directStatus({...base,installed:undefined}),"sourceStatus.installationUnknown");
 assert.equal(directStatus({...base,failed:true}),"sourceStatus.installationUnknown");
 assert.equal(directStatus({...base,bound:false}),"sourceStatus.installationUnknown");
});
test("confirmed absence and manual version have distinct labels",()=>{
 assert.equal(directStatus({...base,installed:null}),"sourceStatus.notInstalled");
 assert.equal(directStatus({...base,manual:true,installed:undefined}),"sourceStatus.manualVersion");
});
test("four component versions retain update, current and uncertain state distinctions",()=>{
 assert.equal(directStatus(base),"sourceStatus.upToDate");
 assert.equal(directStatus({...base,installed:"4.0.0.8",current:false,update:true}),"sourceStatus.updateAvailable");
 assert.equal(directStatus({...base,current:false}),"sourceStatus.installedVersionReview");
 assert.equal(directStatus({...base,releaseKnown:false}),"sourceStatus.installedReleaseUnknown");
 assert.equal(directStatus({...base,blocked:true}),"detail.releaseBlocked");
 assert.equal(directStatus({...base,repair:true}),"portable.repairHint");
 assert.equal(directStatus({...base,checking:true}),"sourceStatus.checking");
});

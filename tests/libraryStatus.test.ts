import test from "node:test";
import assert from "node:assert/strict";
import {directStatus,confirmedAbsent,cardActivation,nativePresenceLabel,versionEvidenceLabel,type DirectStatusInput,primaryAction,observedOperationVersion} from "../src/lib/libraryStatus.ts";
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

test("not-installed filter never equates pending, partial or failed observations with absence",()=>{
 const absent={installed:null,bound:true,checking:false,failed:false,manual:false,complete:true};
 assert.equal(confirmedAbsent(absent),true);
 for(const patch of [{installed:undefined},{installed:""},{installed:"4.0.0.9"},{bound:false},{checking:true},{failed:true},{manual:true},{complete:false}])assert.equal(confirmedAbsent({...absent,...patch}),false);
});
test("card keyboard activation ignores nested controls and key repeats",()=>{
 assert.equal(cardActivation("Enter",true,false),true);
 assert.equal(cardActivation(" ",true,false),true);
 assert.equal(cardActivation("Enter",false,false),false);
 assert.equal(cardActivation(" ",true,true),false);
 assert.equal(cardActivation("Escape",true,false),false);
});

test("native detail presence labels require complete current inventory",()=>{
 assert.equal(nativePresenceLabel(true,null,false,false),"nativeManagers.unknownInstalled");
 assert.equal(nativePresenceLabel(true,"1.2",false,false),"nativeManagers.unknownInstalled");
 assert.equal(nativePresenceLabel(false,"1.2",true,false),"nativeManagers.disabled");
 assert.equal(nativePresenceLabel(true,"1.2",true,true),"sourceStatus.checking");
 assert.equal(nativePresenceLabel(true,null,true,false),"sourceStatus.notInstalled");
 assert.equal(nativePresenceLabel(true,"1.2",true,false),"nativeManagers.installedConfirmed");
});

test("cached or incomplete versions are never labelled as verified installed versions",()=>{
 const input={manual:false,observed:"4.0.0.9",checking:false,failed:false,complete:true};
 assert.equal(versionEvidenceLabel(input),"detail.installedVersion");
 for(const patch of [{checking:true},{failed:true},{complete:false},{observed:undefined}])assert.equal(versionEvidenceLabel({...input,...patch}),"cards.lastKnown");
 assert.equal(versionEvidenceLabel({...input,manual:true}),"cards.manuallySet");
});

test("install/update primary action never falls through to uninstall",()=>{
 const base={allowed:true,trackingOnly:false,blocked:false,bound:true,observed:"4.0.0.9",uncertain:false,repair:false,update:false,review:false};
 assert.equal(primaryAction(base),"current");
 assert.equal(primaryAction({...base,update:true}),"update");
 assert.equal(primaryAction({...base,review:true}),"review");
 assert.equal(primaryAction({...base,observed:null,update:true}),"install");
 assert.equal(primaryAction({...base,observed:undefined,update:true}),"unknown");
 assert.equal(primaryAction({...base,uncertain:true}),"unknown");
 assert.equal(primaryAction({...base,blocked:true}),"blocked");
 assert.equal(primaryAction({...base,trackingOnly:true}),"download");
 assert.equal(primaryAction({...base,repair:true}),"repair");
 assert.equal(primaryAction({...base,bound:false,observed:undefined}),"install");
});

test("operation evidence cannot be manufactured by cached or manual versions",()=>{
 const base={bound:true,observed:"4.0.0.9",uncertain:false};
 assert.equal(observedOperationVersion(base),"4.0.0.9");
 assert.equal(observedOperationVersion({...base,observed:null}),null);
 for(const input of [{...base,bound:false},{...base,uncertain:true},{...base,observed:undefined},{...base,observed:" "},{...base,observed:"v1\n"}])assert.equal(observedOperationVersion(input),undefined);
});

import test from "node:test";
import assert from "node:assert/strict";
import {startupRows,canControlStartupRuntime,canToggleStartup,type StartupEntry,type StartupInventory} from "../src/lib/startupContract.ts";

const row:StartupEntry={adapter:"systemd-user",id:"sample.service",name:"Sample",scope:"user",kind:"service",trigger:"default.target",configured:"enabled",runtime:"active",revision:"a".repeat(64),canToggle:true,canReview:true,runtimeActions:["stop","restart","invalid"]};
const inventory:StartupInventory={contractVersion:1,cancelled:false,adapters:[{adapter:"systemd-user",entries:[row],complete:true}]};

test("runtime control requires an explicit reviewed user service action",()=>{
    const [reviewed]=startupRows(inventory,"service","sample");
    assert.equal(canControlStartupRuntime(reviewed,"stop"),true);
    assert.equal(canControlStartupRuntime(reviewed,"invalid"),false);
    assert.equal(canControlStartupRuntime({...row,scope:"system"},"stop"),false);
    assert.equal(canControlStartupRuntime({...row,revision:"bad"},"stop"),false);
    assert.equal(canControlStartupRuntime({...row,kind:"application"},"stop"),false);
    assert.equal(canToggleStartup(row),true);
});
test("cancelled and incomplete inventories remove service runtime capabilities",()=>{
    assert.equal(canControlStartupRuntime(startupRows({...inventory,cancelled:true},"service","")[0],"stop"),false);
    assert.equal(canControlStartupRuntime(startupRows({...inventory,adapters:[{...inventory.adapters[0],complete:false}]},"service","")[0],"stop"),false);
});

test("runtime buttons are restricted to stable states and the supported user-service adapter",()=>{
 for(const bad of [{...row,adapter:"windows-services"},{...row,runtime:"activating"},{...row,runtime:"inactive"}])assert.equal(canControlStartupRuntime(bad,"stop"),false);
 assert.equal(canControlStartupRuntime({...row,runtimeActions:["start","stop"]},"start"),false);
 assert.equal(canControlStartupRuntime({...row,runtime:"failed",runtimeActions:["start"]},"start"),true);
});

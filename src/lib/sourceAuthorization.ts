import type {TrackedSource} from "./catalog.ts";
import {reviewOnlyEntry} from "./automaticConsent.ts";
type Catalog = {sources:TrackedSource[];plugins:Record<string,unknown>};
const record=(v:unknown):v is Record<string,unknown>=>!!v&&typeof v==="object"&&!Array.isArray(v);

/** Only configuration fields, never transient release/status observations. */
export function executionBinding(source:TrackedSource):string{
  const p=source.packageIdentity,o=source.nativeOptions;
  return JSON.stringify([
    source.url,source.privateProvider,source.appIdentifier,source.installerDirectory,source.trackingOnly??false,source.updateAuthority,
    source.portableDirectory,source.portableExecutable,source.launchArguments,source.launchEnvironment,
    p?[p.manager,p.id,p.source,p.scope,p.variant]:null,
    o?[o.architecture,o.interactive,o.installVersion,o.channel,o.installLocation,o.rpmRepository]:null,
    source.assetExtension,source.assetArchitecture,source.assetPattern,source.assetPatternMode,
    source.updateChannel,source.releaseTagPattern,source.versionExtractionPattern,source.versionExtractionSource
  ]);
}

function omitKeys(value:Record<string,unknown>,ids:Set<string>):Record<string,unknown>{
  return Object.fromEntries(Object.entries(value).filter(([id])=>!ids.has(id)));
}

/** A local authorization cannot survive a changed binding and later reappear
 * when the user switches back. Preserve unrelated apps and library metadata. */
export function revokeChangedBindings<T extends Catalog>(previous:Catalog,next:T):T{
  const old=new Map(previous.sources.map(row=>[row.id,executionBinding(row)]));
  const nextBindings=new Map(next.sources.map(row=>[row.id,executionBinding(row)]));
  const changed=new Set<string>();
  for(const [id,binding] of old)if(nextBindings.get(id)!==binding)changed.add(id);
  for(const id of nextBindings.keys())if(!old.has(id))changed.add(id);
  if(!changed.size)return next;
  const plugins={...next.plugins};
  // Signature rules are restrictions, not installation consent. Retain them
  // for a changed existing source so a new binding cannot silently bypass review.
  const membership=new Set([...changed].filter(id=>!old.has(id)||!nextBindings.has(id)));
  if(record(plugins.detachedSignatures))plugins.detachedSignatures=omitKeys(plugins.detachedSignatures,membership);
  if(record(plugins.resumeSessions))plugins.resumeSessions=omitKeys(plugins.resumeSessions,changed);
  const interrupted=Object.fromEntries([...changed].flatMap(id=>{
    if(!old.has(id)||!nextBindings.has(id))return [];
    const entry=reviewOnlyEntry(previous.plugins.automaticUpdates,id);
    return entry?[[id,entry] as const]:[];
  }));
  if(record(plugins.automaticUpdates)||Object.keys(interrupted).length){
    const automatic=record(plugins.automaticUpdates)?{...plugins.automaticUpdates}:{};
    for(const key of ["apps","appPolicies"]){
      if(record(automatic[key]))automatic[key]=omitKeys(automatic[key],changed);
    }
    if(Object.keys(interrupted).length)automatic.apps={...(record(automatic.apps)?automatic.apps:{}),...interrupted};
    plugins.automaticUpdates=automatic;
  }
  if(Array.isArray(plugins.automationJobs)){
    plugins.automationJobs=plugins.automationJobs.filter(job=>!record(job)||typeof job.sourceId!=="string"||!changed.has(job.sourceId));
  }
  if(record(plugins.updateChecks)){
    const checks={...plugins.updateChecks};
    for(const key of ["attempts","notified","notificationIntents"]){
      if(record(checks[key]))checks[key]=omitKeys(checks[key],changed);
    }
    plugins.updateChecks=checks;
  }
  return {...next,plugins};
}

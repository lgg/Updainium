/** Revalidate consent for every newly observed portable projection, including
 * observations made after the write journal has been persisted. */
export function requireSyncPrivacy(allowed:boolean|undefined,content:string,privateSources:(content:string)=>boolean):void{
 if(allowed!==true&&privateSources(content))throw Error("Private repository identities require separate Gist synchronization consent.");
}

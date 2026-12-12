import {getSetting,setSetting} from "./settings.svelte";
import {showSnackbar} from "./snackbar.svelte";
type Filters=Record<string,string|boolean>;
let pending:Filters|undefined;
let inFlight:Filters|undefined;
let timer:ReturnType<typeof setTimeout>|undefined;
let writing:Promise<void>|undefined;
const same=(a:unknown,b:unknown)=>JSON.stringify(a)===JSON.stringify(b);
export function reviewedLibraryFilters():unknown{return pending??inFlight??getSetting("plugins.libraryFilters");}
export function scheduleLibraryFilters(value:Filters){
  if(same(value,pending??inFlight??getSetting("plugins.libraryFilters")))return;
  pending={...value};
  if(timer!==undefined)clearTimeout(timer);
  timer=setTimeout(()=>{void flushLibraryFilters();},250);
}
export function flushLibraryFilters():Promise<void>{
  if(timer!==undefined)clearTimeout(timer);timer=undefined;
  if(writing)return writing;
  if(!pending)return Promise.resolve();
  writing=(async()=>{
    while(pending){
      const reviewed=pending;pending=undefined;inFlight=reviewed;
      try{if(!same(reviewed,getSetting("plugins.libraryFilters")))await setSetting("plugins.libraryFilters",reviewed);}
      catch(error){showSnackbar(String(error),6000,"error");}
      finally{inFlight=undefined;}
    }
  })().finally(()=>{writing=undefined;if(pending)void flushLibraryFilters();});
  return writing;
}

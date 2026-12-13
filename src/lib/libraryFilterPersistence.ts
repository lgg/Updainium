import {getSetting,updateSettings} from "./settings.svelte";
import {showSnackbar} from "./snackbar.svelte";
import {t} from "./i18n";
import {createLibraryFilterQueue,filterRevision} from "./libraryFilterQueue";
const listeners=new Set<(committed:unknown)=>void>();
const queue=createLibraryFilterQueue(
  ()=>getSetting("plugins.libraryFilters"),
  async(expected,value)=>{
    await updateSettings(current=>{
      if(filterRevision(current.plugins.libraryFilters)!==expected)throw Error(t("settings.libraryFiltersChanged"));
      return {...current,plugins:{...current.plugins,libraryFilters:value}};
    });
  },
  (error,committed)=>{
    showSnackbar(t("errors.couldNotSaveViewPreference",{error:String(error)}),6000,"error");
    for(const listener of listeners)listener(committed);
  },
);
export const reviewedLibraryFilters=queue.review;
export const scheduleLibraryFilters=queue.schedule;
export const flushLibraryFilters=queue.flush;
export const drainLibraryFilters=queue.drain;
export function onLibraryFilterWriteFailure(listener:(committed:unknown)=>void):()=>void{
  listeners.add(listener);return ()=>{listeners.delete(listener);};
}

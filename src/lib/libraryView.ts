export type LibraryScreen = "library" | `details:${string}` | `edit:${string}` | "add";

export function libraryScreen(add:boolean,editing:string|null,selected:string|null):LibraryScreen{
  if(add)return editing?`edit:${editing}`:"add";
  return selected?`details:${selected}`:"library";
}

export function createLibraryScrollState(initialOffset=0){
  let current:LibraryScreen="library";
  const positions=new Map<LibraryScreen,number>();
  if(Number.isFinite(initialOffset)&&initialOffset>=0)positions.set("library",initialOffset);
  return {
    libraryOffset:()=>positions.get("library")??0,
    offset:(screen:LibraryScreen)=>positions.get(screen)??0,
    observe(screen:LibraryScreen,offset:number){
      if(screen===current&&Number.isFinite(offset)&&offset>=0)positions.set(screen,offset);
    },
    change(next:LibraryScreen){
      if(next===current)return undefined;
      // Retain list and detail position only while an edit is open.
      if(next==="library"){
        for(const key of positions.keys())if(key!=="library")positions.delete(key);
      }else if(next.startsWith("details:")){
        for(const key of positions.keys())if(key!=="library"&&key!==next)positions.delete(key);
      }
      current=next;
      return positions.get(next)??0;
    },
  };
}

export type LibraryViewPreferences = {
  filter:string;filterName:string;filterAuthor:string;filterAppId:string;filterSource:string;filterCategory:string;filterSystemCategory:string;filterTag:string;
  filterUpdatedOnly:boolean;filterNotInstalledOnly:boolean;filterIntelOnly:boolean;filterDiscontinued:boolean;filterCheckFailures:boolean;filterFavorites:boolean;filterRecent:boolean;
  primaryView:"all"|"ignored";scrollTop:number;
};
export function createLibraryViewCache(){
  let saved:LibraryViewPreferences|null=null;
  return {
    read:()=>saved?{...saved}:null,
    save:(value:LibraryViewPreferences)=>{saved={...value,scrollTop:Number.isFinite(value.scrollTop)&&value.scrollTop>=0?value.scrollTop:0};},
  };
}
export const libraryViewCache=createLibraryViewCache();

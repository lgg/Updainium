export type LibraryScreen = "library" | `details:${string}` | `edit:${string}` | "add";

export function libraryScreen(add:boolean,editing:string|null,selected:string|null):LibraryScreen{
  if(add)return editing?`edit:${editing}`:"add";
  return selected?`details:${selected}`:"library";
}

export function createLibraryScrollState(){
  let current:LibraryScreen="library";
  const positions=new Map<LibraryScreen,number>();
  return {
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

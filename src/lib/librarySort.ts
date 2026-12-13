export const librarySortFields=["name","author","lastUpdated","updateStatus","pinned","favorites","provider"] as const;
export type LibrarySort={sortBy:typeof librarySortFields[number];sortDirection:"asc"|"desc"};
export function readLibrarySort(raw:unknown):LibrarySort{
 const row=raw&&typeof raw==="object"&&!Array.isArray(raw)?raw as Record<string,unknown>:{};
 return {sortBy:librarySortFields.includes(row.sortBy as LibrarySort["sortBy"])?row.sortBy as LibrarySort["sortBy"]:"name",sortDirection:row.sortDirection==="desc"?"desc":"asc"};
}
export function patchLibrarySort(raw:unknown,patch:Partial<LibrarySort>):LibrarySort{
 if(patch.sortBy!==undefined&&!librarySortFields.includes(patch.sortBy)||patch.sortDirection!==undefined&&!["asc","desc"].includes(patch.sortDirection))throw Error("Invalid library sort.");
 return readLibrarySort({...readLibrarySort(raw),...patch});
}

/** Both manually added and shared-catalog GitHub rows can have a derived
 * display label. Preserve custom labels; fold only labels equal to the exact
 * canonical repository path with or without the generated hostname prefix. */
export function canonicalGitHubLabel(repo:string,canonicalUrl:string):string{
 const url=new URL(canonicalUrl);
 if(url.origin!=="https://github.com")return repo;
 const path=url.pathname.slice(1);
 const label=repo.replace(/\/$/,"").toLowerCase();
 return label===path||label==="github.com/"+path?path:repo;
}

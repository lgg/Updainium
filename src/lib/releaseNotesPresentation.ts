import type {TrackedSource} from "./catalog.ts";

/** Never disclose private repository paths through implicit image requests. */
export function githubReleaseImageBase(source:Pick<TrackedSource,"url"|"privateProvider"|"releaseTag">|undefined):string|null{
  if(!source||source.privateProvider||!source.releaseTag)return null;
  try{
    const url=new URL(source.url);
    if(url.origin!=="https://github.com"||url.username||url.password||url.search||url.hash)return null;
    const parts=url.pathname.replace(/^\//,"").replace(/\/$/,"").split("/");
    if(parts.length!==2||parts.some(part=>!/^[-A-Za-z0-9_.]+$/.test(part)||part==="."||part===".."))return null;
    const tag=source.releaseTag;
    if(/[\\\u0000-\u001f\u007f]/.test(tag)||tag.split("/").some(part=>!part||part==="."||part===".."))return null;
    return `https://raw.githubusercontent.com/${parts.join("/")}/${encodeURIComponent(tag)}/`;
  }catch{return null;}
}

export function privateReleaseNotesHtml(notes:string):string{
  const escapes:Record<string,string>={"&":"&amp;","<":"&lt;",">":"&gt;",'"':"&quot;","'":"&#39;"};
  return '<pre class="private-release-notes">'+notes.replace(/[&<>"']/g,char=>escapes[char]??char)+'</pre>';
}

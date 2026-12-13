export type GistReference={id:string}|{error:"url"|"id"|"revision"};
/** Shared import fetches the latest revision. Never silently reinterpret a
 * permalink to an older revision as permission to import the current file. */
export function sharedGistReference(input:string):GistReference{
 const value=input.trim();
 if(/^[a-f0-9]{1,64}$/i.test(value))return {id:value};
 if(/[\x00-\x20\x7f-\x9f]/.test(value))return {error:"url"};
 const match=/^https:\/\/gist\.github\.com(\/[^?#]*)(?:#[^\r\n]*)?$/i.exec(value);
 if(!match)return {error:value.startsWith("https:")?"url":"id"};
 const path=match[1].replace(/\/$/,"");
 const parts=path.slice(1).split("/");
 if(parts.length===3&&/^[a-z0-9-]{1,39}$/i.test(parts[0])&&/^[a-f0-9]{1,64}$/i.test(parts[1])&&/^[a-f0-9]{40}$/i.test(parts[2]))return {error:"revision"};
 if(parts.length===1&&/^[a-f0-9]{1,64}$/i.test(parts[0]))return {id:parts[0]};
 if(parts.length===2&&/^[a-z0-9-]{1,39}$/i.test(parts[0])&&/^[a-f0-9]{1,64}$/i.test(parts[1]))return {id:parts[1]};
 return {error:"url"};
}

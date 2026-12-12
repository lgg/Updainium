import {cp,mkdir,mkdtemp,readFile,stat,lstat,writeFile,rm} from "node:fs/promises";
import {tmpdir} from "node:os";
import {dirname,join,resolve,sep} from "node:path";
import {fileURLToPath} from "node:url";
const root=fileURLToPath(new URL("../",import.meta.url));
const pages=["index.html","guide/index.html","developers/index.html","catalogs/index.html"];
const strip=x=>x.replace(/<[^>]*>/g," ").replace(/&amp;/g,"&").replace(/&lt;/g,"<").replace(/&gt;/g,">").replace(/\s+/g," ").trim();
export function makeIndex(htmlPages){
 const rows=[];
 for(const [path,html] of Object.entries(htmlPages)){
  const title=strip(html.match(/<h1>([\s\S]*?)<\/h1>/)[1]);
  for(const m of html.matchAll(/<section id="([^"]+)">([\s\S]*?)<\/section>/g)){
   const heading=m[2].match(/<h2>([\s\S]*?)<\/h2>/);
   if(heading)rows.push({title:title+" — "+strip(heading[1]),path:path.replace(/index\.html$/,"")+"#"+m[1],text:strip(m[2])});
  }
 }
 return rows;
}
async function checkLink(out,from,raw){
 if(/^(https:\/\/|updainium:)/.test(raw))return;
 if(/^[a-z][a-z0-9+.-]*:/i.test(raw)||raw.startsWith("//"))throw Error("Unsafe link: "+raw);
 const [path,hash]=raw.split("#");
 let target=path?resolve(dirname(from),decodeURIComponent(path.split("?")[0])):from;
 if(target!==out&&!target.startsWith(out+sep))throw Error("Outside site: "+raw);
 if((await stat(target)).isDirectory())target=join(target,"index.html");
 if(!(await stat(target)).isFile())throw Error("Not a file: "+raw);
 if(hash&&target.endsWith(".html")){
  const ids=[...(await readFile(target,"utf8")).matchAll(/\bid=["']([^"']+)["']/g)].map(m=>m[1]);
  if(!ids.includes(decodeURIComponent(hash)))throw Error("Missing anchor: "+raw+" in "+from);
 }
}
export async function buildSite(source=root){
 const out=await mkdtemp(join(tmpdir(),"updainium-site-"));
 try{
  // Publish an explicit allowlist, not the entire source directory.
  for(const name of [...pages,"site.css","site.js","site-model.js","catalog-schema.json","example-catalog.json","robots.txt","sitemap.xml"]){
   const dest=join(out,name);
   await mkdir(dirname(dest),{recursive:true});
   const input=join(source,"site",name);
   const meta=await lstat(input);
   if(!meta.isFile()||meta.isSymbolicLink())throw Error("Unsafe static source: "+name);
   await cp(input,dest);
  }
  await mkdir(join(out,"assets"),{recursive:true});
  for(const name of ["1.png","1-dark.png","2.png","2-dark.png","3.png","3-dark.png"]){const input=join(source,"static",name);if(!(await lstat(input)).isFile())throw Error("Unsafe screenshot: "+name);await cp(input,join(out,"assets",name));}
  const example=join(source,"examples/theme/updainium-theme.json");if(!(await lstat(example)).isFile())throw Error("Unsafe theme example.");await cp(example,join(out,"example-theme.json"));
  const htmlPages={};let links=0;
  for(const path of pages){
   const from=join(out,path),html=await readFile(from,"utf8");htmlPages[path]=html;
   const ids=[...html.matchAll(/\bid=["']([^"']+)["']/g)].map(m=>m[1]);
   if(new Set(ids).size!==ids.length)throw Error("Duplicate ID: "+path);
   for(const m of html.matchAll(/\b(?:href|src|data-light|data-dark)=["']([^"']+)["']/g)){await checkLink(out,from,m[1]);links++;}
  }
  const index=makeIndex(htmlPages);
  for(const row of index)await checkLink(out,join(out,"index.html"),row.path);
  await writeFile(join(out,"search.json"),JSON.stringify(index,null,2)+"\n");
  await writeFile(join(out,".nojekyll"),"");
  return {out,links,sections:index.length};
 }catch(error){await rm(out,{recursive:true,force:true});throw error;}
}
if(process.argv[1]&&resolve(process.argv[1])===fileURLToPath(import.meta.url))console.log(await buildSite());

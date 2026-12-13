export type AppearanceFiles={theme?:string;customCss?:string;keymap?:Record<string,string>;themes:Record<string,string>};
export type PortableAppearance=AppearanceFiles&{locale?:string};
const bytes=(text:string)=>new TextEncoder().encode(text).length;
export const themeName=(name:unknown):name is string=>typeof name==="string"&&/^[A-Za-z0-9][A-Za-z0-9._ -]{0,119}\.css$/i.test(name)&&!name.includes("..")&&!/ \.css$/i.test(name)&&!/^(?:con|prn|aux|nul|com[0-9]|lpt[0-9])(?:[. ]|$)/i.test(name);
const record=(v:unknown):v is Record<string,unknown>=>!!v&&typeof v==="object"&&!Array.isArray(v);
export function safeCss(css:string):boolean{
  if(bytes(css)>128*1024||/[\\\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f-\u009f]/.test(css))return false;
  // Backups preserve the raw CSS, including comments; do not export recognizable credential markers.
  if(/(?:gh[pousr]_|github_pat_|Bearer\s|(?:^|[^A-Za-z0-9_-])(?:token|secret|password)\s*[:=])/i.test(css))return false;
  const compact=css.replace(/\/\*[\s\S]*?\*\//g,"").replace(/\s/g,"").toLowerCase();
  return !/\/\*|@|url\(|image\(|image-set\(|cross-fade\(|element\(|src\(|paint\(|expression\(|behavior:|-moz-binding|https?:|file:|data:|\/\//.test(compact);
}
export function normalizeAppearance(value:unknown):PortableAppearance{
  if(!record(value)||!record(value.themes))throw new Error("Invalid portable appearance.");
  const themes:Record<string,string>=Object.create(null);
  const names=new Set<string>();let total=0;
  for(const [name,css] of Object.entries(value.themes)){
    if(!themeName(name)||names.has(name.toLowerCase())||typeof css!=="string"||!safeCss(css))throw new Error("Unsafe or invalid portable theme.");
    names.add(name.toLowerCase());themes[name]=css;total+=bytes(css);
  }
  if(names.size>32||total>1024*1024)throw new Error("Portable themes exceed the size limit.");
  const out:PortableAppearance={themes};
  if(value.theme!==undefined){if(value.theme!==""&&(!themeName(value.theme)||!Object.hasOwn(themes,value.theme)))throw new Error("Active portable theme is missing.");out.theme=value.theme as string;}
  if(value.customCss!==undefined){if(typeof value.customCss!=="string"||!safeCss(value.customCss))throw new Error("Unsafe or invalid custom CSS.");out.customCss=value.customCss;}
  if(value.locale!==undefined){if(typeof value.locale!=="string"||!/^[a-z]{2,3}(?:[-_][A-Za-z0-9]{2,8}){0,2}$/.test(value.locale)||value.locale.trim()!==value.locale)throw new Error("Invalid portable locale.");out.locale=value.locale;}
  if(value.keymap!==undefined){
    if(!record(value.keymap)||Object.keys(value.keymap).length>256)throw new Error("Invalid portable keymap.");
    const keys:Record<string,string>=Object.create(null);
    for(const [command,binding] of Object.entries(value.keymap)){
      if(!/^[a-zA-Z0-9][a-zA-Z0-9._-]{0,127}$/.test(command)||["__proto__","constructor","prototype"].includes(command)||typeof binding!=="string"||binding!==""&&! /^(?:(?:mod|meta|cmd|command|ctrl|alt|shift)\+){0,4}[a-z0-9_.,;:'\[\]\/=`-]{1,32}$/i.test(binding))throw new Error("Invalid portable key binding.");
      keys[command]=binding;
    }
    out.keymap=keys;
  }
  return out;
}

import {BaseDirectory} from "@tauri-apps/api/path";
import {exists,readTextFile,writeTextFile,mkdir,remove} from "@tauri-apps/plugin-fs";
import {getLocale,locale,locales} from "./i18n.ts";
import {getActiveThemeName,listInstalledThemes,loadActiveTheme,loadCustomStyles} from "./themes.ts";
import {initKeymap} from "./keymap.ts";
import {normalizeAppearance,validThemeName,safeBackupCss,type AppearanceBackup} from "./backupPreferences.ts";

const options={baseDir:BaseDirectory.AppConfig};
async function read(path:string){return await exists(path,options)?await readTextFile(path,options):undefined;}
export async function collectAppearance():Promise<AppearanceBackup>{
  const themes:Record<string,string>={};
  for(const name of await listInstalledThemes()){
    if(!validThemeName(name))continue;
    const css=await read("themes/"+name);
    if(css===undefined)continue;
    if(!safeBackupCss(css))throw new Error("Theme "+name+" contains CSS outside the portable offline subset. Export cannot include it safely.");
    themes[name]=css;
  }
  const styles=await read("styles.css");
  const keymap=await read("keymap.json");
  const activeTheme=await getActiveThemeName();
  return normalizeAppearance({locale:getLocale(),activeTheme,themes,customCss:styles,keymap:keymap===undefined?undefined:JSON.parse(keymap)})!;
}
export async function applyAppearanceBackup(input:AppearanceBackup):Promise<()=>Promise<void>>{
  const value=normalizeAppearance(input)!;
  const previousLocale=getLocale();
  if(value.locale!==undefined&&!locales.some(item=>item.value===value.locale))throw new Error("This build does not provide the backed-up locale.");
  if(value.activeTheme && !(value.themes && Object.hasOwn(value.themes,value.activeTheme))){
    const css=await read("themes/"+value.activeTheme);
    if(css===undefined||!safeBackupCss(css))throw new Error("The selected theme is missing or outside the portable offline CSS subset.");
  }
  const changes:[string,string|undefined][]=[];
  for(const [name,css] of Object.entries(value.themes??{}))changes.push(["themes/"+name,css]);
  if(value.customCss!==undefined)changes.push(["styles.css",value.customCss]);
  if(value.keymap!==undefined)changes.push(["keymap.json",JSON.stringify(value.keymap,null,2)]);
  if(value.activeTheme!==undefined)changes.push(["theme",value.activeTheme??undefined]);
  const originals=await Promise.all(changes.map(async ([path])=>[path,await read(path)] as const));
  async function write(path:string,content:string|undefined){
    if(content!==undefined){await writeTextFile(path,content,options);}
    else if(await exists(path,options)){await remove(path,options);}
  }
  async function refresh(){await loadActiveTheme();await loadCustomStyles();await initKeymap();}
  const rollback=async()=>{
    const errors:string[]=[];
    for(const [path,content] of [...originals].reverse()){try{await write(path,content);}catch(error){errors.push(String(error));}}
    locale.set(previousLocale);await refresh();
    if(errors.length)throw new Error("Appearance rollback failed: "+errors.join("; "));
  };
  try{
    if(value.themes&&Object.keys(value.themes).length)await mkdir("themes",{...options,recursive:true});
    for(const [path,content] of changes){await write(path,content);if(await read(path)!==content)throw new Error("Appearance write verification failed: "+path);}
    if(value.locale!==undefined)locale.set(value.locale);
    await refresh();
    return rollback;
  }catch(error){try{await rollback();}catch(failure){throw new Error(String(error)+"; "+String(failure));}throw error;}
}

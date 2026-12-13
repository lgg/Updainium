const modifiers=["mod","meta","ctrl","alt","shift"] as const;
const namedKeys=new Set(["space","plus","enter","tab","escape","backspace","delete","insert","home","end","pageup","pagedown","arrowup","arrowdown","arrowleft","arrowright","pause","printscreen","contextmenu","capslock","numlock","scrolllock","clear","help","select","execute","cancel","find","undo","redo","copy","cut","paste","audiovolumemute","audiovolumedown","audiovolumeup","mediaplaypause","mediaplay","mediapause","mediastop","mediatracknext","mediatrackprevious","browserback","browserforward","browserrefresh","browserstop","browsersearch","browserfavorites","browserhome"]);
export function supportedShortcutKey(key:string):boolean{
  return namedKeys.has(key)||/^f(?:[1-9]|1[0-9]|2[0-4])$/.test(key)||
    [...key].length===1&&!/[\s\p{C}]/u.test(key)&&key!=="+";
}
export function validShortcutCommand(value:string):boolean{
  return /^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/.test(value)&&!["constructor","prototype","__proto__"].includes(value);
}
export function portableCombo(input:unknown):string|undefined{
  if(typeof input!=="string"||input.length>128||/[\x00-\x1f\x7f-\x9f]/.test(input))return undefined;
  if(input==="")return "";
  const parts=input.toLowerCase().split("+").map(part=>part.trim());
  if(parts.length>5||parts.some(part=>!part))return undefined;
  const key=parts.pop()!;
  const aliases=(part:string)=>part==="cmd"||part==="command"?"meta":part;
  const logical=parts.map(aliases);
  if(!supportedShortcutKey(key)||[...modifiers,"cmd","command"].includes(key as typeof modifiers[number])||logical.some(part=>!modifiers.includes(part as typeof modifiers[number]))||new Set(logical).size!==logical.length)return undefined;
  return [...modifiers.filter(part=>logical.includes(part)),key].join("+");
}
export type KeymapLoadReview={bindings:Record<string,string>;rejected:string[];invalid:boolean};
export function reviewKeymap(input:unknown,defaults:Record<string,string>):KeymapLoadReview{
  if(!input||typeof input!=="object"||Array.isArray(input)||Object.keys(input).length>256)return {bindings:{},rejected:[],invalid:true};
  const bindings={...defaults},rejected:string[]=[];
  for(const [command,binding] of Object.entries(input)){
    if(!validShortcutCommand(command)){rejected.push("(invalid command)");continue;}
    const combo=portableCombo(binding);
    if(combo===undefined){
      // An invalid explicit override must not reactivate a default or plugin.
      bindings[command]="";rejected.push(command);
    }else bindings[command]=combo;
  }
  return {bindings,rejected,invalid:false};
}
export function resolveCombo(input:string,mac:boolean):string{
  const logical=portableCombo(input);
  if(!logical)return "";
  const parts=logical.split("+"),key=parts.pop()!;
  const physical=new Set(parts.map(part=>part==="mod"?(mac?"meta":"ctrl"):part));
  return [...modifiers.filter(part=>part!=="mod"&&physical.has(part)),key].join("+");
}
export function shortcutConflicts(keymap:Record<string,string>):Record<string,string[]>{
  const groups=new Map<string,string[]>();
  for(const [command,binding] of Object.entries(keymap)){
    if(!binding)continue;
    const ids=groups.get(binding)??[];ids.push(command);groups.set(binding,ids);
  }
  return Object.fromEntries([...groups].filter(([,ids])=>ids.length>1).map(([binding,ids])=>[binding,ids.sort()]));
}
export function uniqueShortcut(keymap:Record<string,string>,combo:string):string|undefined{
  if(!combo)return undefined;
  const matching=Object.entries(keymap).filter(([,binding])=>binding===combo);
  return matching.length===1?matching[0][0]:undefined;
}

export type ShortcutReviewState="active"|"conflict"|"unbound"|"unavailable"|"invalid";
export function reviewShortcutBindings(keymap:Record<string,string>,available:ReadonlySet<string>,rejected:ReadonlySet<string>=new Set()){
  const conflicting=new Set(Object.values(shortcutConflicts(keymap)).flat());
  return Object.entries(keymap).sort(([a],[b])=>a.localeCompare(b)).map(([id,binding])=>{
    const state:ShortcutReviewState=rejected.has(id)?"invalid":!binding?"unbound":conflicting.has(id)?"conflict":available.has(id)?"active":"unavailable";
    return {id,binding,state};
  });
}

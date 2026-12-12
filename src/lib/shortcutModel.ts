const modifiers=["mod","meta","ctrl","alt","shift"] as const;
export function portableCombo(input:unknown):string|undefined{
  if(typeof input!=="string"||input.length>128||/[\x00-\x1f\x7f-\x9f]/.test(input))return undefined;
  if(input==="")return "";
  const parts=input.toLowerCase().split("+").map(part=>part.trim());
  if(parts.length>5||parts.some(part=>!part))return undefined;
  const key=parts.pop()!;
  const aliases=(part:string)=>part==="cmd"||part==="command"?"meta":part;
  const logical=parts.map(aliases);
  if([...modifiers,"cmd","command"].includes(key as typeof modifiers[number])||logical.some(part=>!modifiers.includes(part as typeof modifiers[number]))||new Set(logical).size!==logical.length)return undefined;
  return [...modifiers.filter(part=>logical.includes(part)),key].join("+");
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

export type ShortcutReviewState="active"|"conflict"|"unbound"|"unavailable";
export function reviewShortcutBindings(keymap:Record<string,string>,available:ReadonlySet<string>){
  const conflicting=new Set(Object.values(shortcutConflicts(keymap)).flat());
  return Object.entries(keymap).sort(([a],[b])=>a.localeCompare(b)).map(([id,binding])=>{
    const state:ShortcutReviewState=!binding?"unbound":conflicting.has(id)?"conflict":available.has(id)?"active":"unavailable";
    return {id,binding,state};
  });
}

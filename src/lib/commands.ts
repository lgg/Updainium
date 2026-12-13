import {notifyObserver} from "./progressObservers.ts";
import {guiShutdown} from "./guiShutdown.ts";

export type Command = {
  id: string;
  title: string;
  category?: string;
  keywords?: string[];
  when?: () => boolean;
  run: () => void | Promise<void>;
};

const commands = new Map<string, {command:Command}[]>();
const reported=new WeakSet<Command>();
const listeners=new Set<()=>void>();
function changed():void{
  for(const listener of [...listeners])if(listeners.has(listener))notifyObserver(listener,undefined);
}
export function onCommandsChanged(listener:()=>void):()=>void{
  listeners.add(listener);
  return ()=>{listeners.delete(listener);};
}
export function registerCommand(command: Command): () => void {
  const stack=commands.get(command.id)??[];
  const registration={command};stack.push(registration);commands.set(command.id,stack);
  let disposed=false;
  changed();
  return ()=>{
    if(disposed)return;disposed=true;
    const current=commands.get(command.id);
    if(!current)return;
    const index=current.indexOf(registration);
    if(index<0)return;
    current.splice(index,1);
    if(!current.length)commands.delete(command.id);
    changed();
  };
}
export function unregisterCommand(id:string):void{if(commands.delete(id))changed();}
function available(command:Command):boolean{
  try{return !command.when||command.when();}
  catch(error){if(!reported.has(command)){reported.add(command);console.error("Command availability failed",command.id,error);}return false;}
}
export function listCommands():Command[]{
  return [...commands.values()].flatMap(stack=>stack.length?[stack[stack.length-1].command]:[]).filter(available).sort((a,b)=>a.title.localeCompare(b.title));
}
export function findCommands(query:string):Command[]{
  const normalized=query.trim().toLowerCase(),matches=listCommands();
  if(!normalized)return matches;
  return matches.filter(command=>[command.title,command.category,...(command.keywords??[])].filter((value):value is string=>Boolean(value)).join(" ").toLowerCase().includes(normalized));
}
export async function executeCommand(id:string,reviewed?:Command):Promise<void>{
  const current=()=>commands.get(id)?.at(-1)?.command;
  const command=current();
  if(!command)throw Error("Unknown command: "+id);
  if(reviewed!==undefined&&reviewed!==command)throw Error("Command changed; open the command palette again.");
  if(!available(command)||current()!==command)throw Error("Command is no longer available: "+id);
  await guiShutdown.track(()=>command.run());
}

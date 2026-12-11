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
export function registerCommand(command: Command): () => void {
  const stack=commands.get(command.id)??[];
  const registration={command};stack.push(registration);commands.set(command.id,stack);
  let disposed=false;
  return ()=>{
    if(disposed)return;disposed=true;
    const current=commands.get(command.id);
    if(!current)return;
    const index=current.indexOf(registration);
    if(index>=0)current.splice(index,1);
    if(!current.length)commands.delete(command.id);
  };
}
export function unregisterCommand(id:string):void{commands.delete(id);}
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
export async function executeCommand(id:string):Promise<void>{
  const command=commands.get(id)?.at(-1)?.command;
  if(!command)throw Error("Unknown command: "+id);
  if(!available(command))return;
  await command.run();
}

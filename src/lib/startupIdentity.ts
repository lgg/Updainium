/** Windows startup names are case-insensitive; Unix service and desktop
 * identities remain exact. Keys include the adapter namespace. */
export function startupIdentityKey(adapter:string,id:string):string{
 return JSON.stringify([adapter,adapter.startsWith("windows-")?id.toLowerCase():id]);
}

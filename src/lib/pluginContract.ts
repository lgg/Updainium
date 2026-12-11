/** Validate manifest-relative paths before accessing plugin storage. */
export function pluginRelativePath(value:unknown):string{
  if(typeof value!=="string"||!value||value.length>240||/[\\:\x00-\x1f\x7f]/.test(value))throw Error("Invalid plugin path");
  const parts=value.split("/");
  if(parts.length>12||parts.some(part=>!part||part==="."||part===".."||/[. ]$/.test(part)||/^(con|prn|aux|nul|com[1-9]|lpt[1-9])(?:\.|$)/i.test(part)))throw Error("Invalid plugin path");
  if(!/\.(?:m?js|json)$/i.test(value))throw Error("Unsupported plugin file type");
  return value;
}

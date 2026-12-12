// Stable catalog identifiers are shared by the GUI, persisted settings and CLI.
// Object prototype keys are excluded even when the syntax is otherwise valid.
const reserved=new Set(["constructor","prototype","toString","toLocaleString","valueOf","hasOwnProperty","isPrototypeOf","propertyIsEnumerable"]);
export function validSourceId(value:unknown):value is string{
 return typeof value==="string"&&value.trim()===value&&/^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/.test(value)&&!reserved.has(value);
}

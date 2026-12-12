import type {InventoryAdapter} from "./localInventory.ts";
import contract from "./inventoryContract.json" with {type:"json"};
const nativeSources=contract.nativeSources as Readonly<Record<string,Readonly<Record<string,InventoryAdapter>>>>;
export function nativeInventoryAdapter(platform:string,source:string):InventoryAdapter|undefined{
  if(!Object.hasOwn(nativeSources,platform))return;
  const sources=nativeSources[platform];
  return Object.hasOwn(sources,source)?sources[source]:undefined;
}

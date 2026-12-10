export type AdoptionPreview={directory:string;version:string;ownedCount:number;extraCount:number;ownedSample:string[];extraSample:string[];executables:string[];revision:string};
export type PortableDiscovery={candidates:{directory:string;executable:string}[];visited:number;complete:boolean;cancelled:boolean;reason?:string|null};

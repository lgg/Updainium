export function editorReviewKey(instance:number,fields:readonly unknown[]):string {
 return JSON.stringify([instance,...fields]);
}
export function reviewIsCurrent(review:string,current:string,open:boolean,disposed:boolean):boolean {
 return open&&!disposed&&review===current;
}
export function editedIgnoreDeadline(previous:string|undefined,initialDays:string,days:string,indefinite:boolean,now=Date.now()):string|undefined {
 if(indefinite)return undefined;
 if(days===initialDays)return previous||undefined;
 const count=Number(days);
 if(!Number.isFinite(count)||count<=0)return undefined;
 const time=now+count*86400000;
 if(!Number.isFinite(time)||time>8640000000000000)throw Error("Invalid ignore deadline.");
 return new Date(time).toISOString();
}

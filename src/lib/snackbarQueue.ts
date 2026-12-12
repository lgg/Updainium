export type SnackbarKind="info"|"error";
export type Notice={message:string;kind:SnackbarKind;timeout:number};
export class SnackbarQueue{
  current:Notice|undefined;
  private errors:Notice[]=[];
  private info:Notice|undefined;
  overflow=0;
  get pendingErrors(){return this.errors.length;}
  push(notice:Notice,held:boolean){
    if(this.current?.message===notice.message&&this.current.kind===notice.kind)return;
    if(notice.kind==="error"){
      if(!this.current||this.current.kind==="info"&&!held){this.current=notice;return;}
      if(this.errors.some(item=>item.message===notice.message))return;
      if(this.errors.length<20)this.errors.push(notice);else this.overflow++;
      return;
    }
    if(!this.current||this.current.kind==="info"&&!held){this.current=notice;return;}
    this.info=notice;
  }
  release(){
    if(this.current?.kind==="info"&&this.errors.length)this.current=this.errors.shift();
  }
  dismiss(){
    this.current=this.errors.shift()??this.info;
    if(this.current===this.info)this.info=undefined;
  }
  clearOverflow(){this.overflow=0;}
}

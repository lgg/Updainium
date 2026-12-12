export function hasBlockingModal(root:Document=document):boolean{
  return Boolean(root.querySelector("dialog[open], .mdc-dialog--open"))||
    Array.from(root.querySelectorAll<HTMLElement>("[role=dialog][aria-modal=true]")).some(node=>
      node.getClientRects().length>0&&getComputedStyle(node).visibility!=="hidden"&&node.getAttribute("aria-hidden")!=="true");
}

<script lang="ts">
  import {invoke} from "@tauri-apps/api/core";
  import {onMount} from "svelte";
  import {t} from "./i18n";
  import type {PrivateProvider} from "./privateRepositories";
  let {provider,repository,disabled=false}:{provider:PrivateProvider;repository:string;disabled?:boolean}=$props();
  let configured=$state<boolean|null>(null);
  let busy=$state(false);
  let token=$state("");
  let error=$state("");
  let disposed=false;
  async function run(action:()=>Promise<void>){
    if(busy||disabled)return;busy=true;error="";
    try{await action();}catch(e){if(!disposed)error=e instanceof Error?e.message:String(e);}
    finally{if(!disposed)busy=false;}
  }
  async function status(){const value=await invoke<boolean>("private_repository_status",{provider,repository});if(!disposed)configured=value;}
  async function save(){
    const accessToken=token.trim();token="";
    await invoke("private_repository_save",{provider,repository,accessToken});await status();
  }
  async function clear(){await invoke("private_repository_clear",{provider,repository});await status();}
  onMount(()=>{void run(status);return()=>{disposed=true;token="";};});
</script>
<section class="private-access">
  <p>{t("privateRepository.hint")}</p>
  <p role="status">{configured===null?t("privateRepository.unknown"):configured?t("privateRepository.configured"):t("privateRepository.missing")}</p>
  <label>{t("privateRepository.token")}<input type="password" autocomplete="off" bind:value={token} disabled={busy||disabled}/></label>
  <div class="private-actions">
    <button type="button" disabled={busy||disabled||!token.trim()} onclick={()=>run(save)}>{t("privateRepository.save")}</button>
    <button type="button" disabled={busy||disabled||configured!==true} onclick={()=>run(clear)}>{t("privateRepository.clear")}</button>
    <button type="button" disabled={busy||disabled} onclick={()=>run(status)}>{t("privateRepository.refresh")}</button>
  </div>
  {#if error}<p role="alert">{error}</p>{/if}
</section>
<style>
  .private-access{border:1px solid currentColor;border-radius:10px;padding:12px;display:grid;gap:8px;}
  .private-access p{margin:0;}
  .private-access label{display:grid;gap:4px;}
  .private-actions{display:flex;flex-wrap:wrap;gap:8px;}
</style>

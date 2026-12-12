<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { t } from "./i18n";
  let provider=$state<"gitlab"|"gitea">("gitlab");
  let origin=$state("https://gitlab.com");
  let token=$state("");
  let account=$state("");
  let checked=$state(false);
  let busy=$state(false);
  let error=$state("");
  function reset(){checked=false;account="";token="";error="";}
  async function run(action:"status"|"save"|"clear"){
    if(busy)return;busy=true;error="";
    if(action==="status"){checked=false;account="";}
    try{
      const args={provider,providerOrigin:origin.trim()};
      if(action==="status"){const value=await invoke<{account:string}|null>("private_provider_status",args);account=value?.account??"";checked=true;}
      else if(action==="save"){
        const value=await invoke<{account:string}>("private_provider_save",{...args,accessToken:token.trim()});account=value.account;token="";checked=true;
      }else{await invoke("private_provider_clear",args);account="";checked=true;}
    }catch(cause){checked=false;account="";token="";error=String(cause);}
    finally{busy=false;}
  }
</script>
<div class="provider-settings">
  <p>{t("privateProvider.settingsHint")}</p>
  <label>{t("privateProvider.provider")}<select bind:value={provider} disabled={busy} onchange={()=>{origin=provider==="gitlab"?"https://gitlab.com":"https://codeberg.org";reset();}}><option value="gitlab">GitLab</option><option value="gitea">Gitea / Forgejo</option></select></label>
  <label>{t("privateProvider.origin")}<input type="url" bind:value={origin} disabled={busy} oninput={reset}/></label>
  <button type="button" disabled={busy||!origin.trim()} onclick={()=>run("status")}>{t("privateProvider.check")}</button>
  {#if checked}<p role="status">{account?t("privateProvider.connected",{account}):t("privateProvider.notConnected")}</p>{/if}
  {#if checked&&account}<button type="button" disabled={busy} onclick={()=>run("clear")}>{t("privateProvider.revoke")}</button>{/if}
  {#if checked}
    <form onsubmit={event=>{event.preventDefault();void run("save");}}>
      <label>{t("privateProvider.token")}<input type="password" bind:value={token} autocomplete="off" disabled={busy} maxlength="4096"/></label>
      <button type="submit" disabled={busy||!token.trim()}>{t("privateProvider.save")}</button>
    </form>
  {/if}
  {#if error}<p role="alert">{error}</p>{/if}
  {#if busy}<p role="status">{t("settingsPage.working")}</p>{/if}
</div>
<style>
  .provider-settings,form,label{display:grid;gap:8px}input,select,button{color:inherit;background:var(--surface);border:1px solid var(--border);border-radius:8px;padding:8px;font:inherit}button{justify-self:start}button:disabled{opacity:.55}button,input,select{min-width:0;max-width:100%}button:focus-visible,input:focus-visible,select:focus-visible{outline:2px solid var(--accent);outline-offset:2px}
</style>

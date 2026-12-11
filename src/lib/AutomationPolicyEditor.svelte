<script lang="ts">
  import {automationModes,defaultAutomationPolicy,effectiveAutomationPolicy,readAutomationOverride,type AutomationMode,type AutomationOverride} from "./automationPolicy";
  import {t} from "./i18n";
  let {config,id,disabled=false,onSave}:{config:unknown;id?:string;disabled?:boolean;onSave:(patch:AutomationOverride)=>Promise<void>}=$props();
  let mode=$state<AutomationMode|"inherit">("inherit");
  let start=$state(""),end=$state("");
  let power=$state<"inherit"|"yes"|"no">("inherit");
  let saving=$state(false),error=$state("");
  const inherited=$derived(id!==undefined);
  const base=$derived(effectiveAutomationPolicy(config)??defaultAutomationPolicy);
  const invalid=$derived(!effectiveAutomationPolicy(config,id));
  const saved=$derived(JSON.stringify(readAutomationOverride(config,id)??null));
  $effect(()=>{
    const raw=JSON.parse(saved) as AutomationOverride|null;
    mode=raw?.mode??(inherited?"inherit":defaultAutomationPolicy.mode);
    start=raw?.windowStart??(inherited?"":defaultAutomationPolicy.windowStart);
    end=raw?.windowEnd??(inherited?"":defaultAutomationPolicy.windowEnd);
    power=raw?.requireAc===undefined?(inherited?"inherit":"no"):raw.requireAc?"yes":"no";
    error="";
  });
  async function save(){
    if(disabled||saving)return;
    saving=true;error="";
    try{
      const patch:AutomationOverride={};
      if(mode!=="inherit")patch.mode=mode;
      if(start)patch.windowStart=start;
      if(end)patch.windowEnd=end;
      if(power!=="inherit")patch.requireAc=power==="yes";
      if(!inherited&&(!start||!end))throw Error(t("automatic.policy.invalid"));
      await onSave(patch);
    }catch(cause){error=cause instanceof Error?cause.message:String(cause);}
    finally{saving=false;}
  }
</script>
<fieldset disabled={disabled||saving} class="policy-editor">
  <legend>{t("automatic.policy.title")}</legend>
  {#if invalid}<p role="alert">{t("automatic.policy.invalid")}</p>{/if}
  <label><span>{t("automatic.policy.mode")}</span><select bind:value={mode}>
    {#if inherited}<option value="inherit">{t("automation.inherit")} — {t("automatic.policy."+base.mode)}</option>{/if}
    {#each automationModes as value}<option {value}>{t("automatic.policy."+value)}</option>{/each}
  </select></label>
  <div class="times">
    <label><span>{t("automatic.policy.start")}{inherited?" ("+base.windowStart+")":""}</span><input type="time" bind:value={start}/></label>
    <label><span>{t("automatic.policy.end")}{inherited?" ("+base.windowEnd+")":""}</span><input type="time" bind:value={end}/></label>
  </div>
  <label><span>{t("automatic.policy.power")}</span><select bind:value={power}>
    {#if inherited}<option value="inherit">{t("automation.inherit")} — {t(base.requireAc?"automation.enabled":"automation.disabled")}</option>{/if}
    <option value="yes">{t("automation.enabled")}</option><option value="no">{t("automation.disabled")}</option>
  </select></label>
  <small>{t(inherited?"automatic.policy.inheritHint":"automatic.policy.hint")}</small>
  {#if error}<p role="alert">{error}</p>{/if}
  <button type="button" onclick={save} disabled={disabled||saving}>{t("actions.save")}</button>
</fieldset>
<style>
  .policy-editor{display:grid;gap:12px;min-width:0;border:1px solid var(--border);border-radius:12px;padding:14px;margin:8px 0;background:var(--surface-raised);color:var(--text)}
  legend{padding:0 6px;font-weight:600}
  label{display:grid;gap:4px;min-width:0;font-size:.9em}
  select,input{box-sizing:border-box;font:inherit;min-width:0;max-width:100%;padding:9px 10px;border:1px solid var(--border);border-radius:9px;background:var(--surface);color:var(--text)}
  select:focus-visible,input:focus-visible,button:focus-visible{outline:2px solid var(--accent);outline-offset:2px}
  .times{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(150px,100%),1fr));gap:8px}
  small{opacity:.8;line-height:1.4}
  p{margin:0}
  button{justify-self:start;border:1px solid var(--border);border-radius:9px;padding:9px 14px;font:inherit;color:var(--text);background:var(--surface);cursor:pointer}
  button:disabled{opacity:.5;cursor:default}
</style>

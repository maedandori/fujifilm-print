const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const vm = require("node:vm");
const path = require("node:path");

const config = {
  api_base_url:"https://demo.invalid",agent_token:"mock-secret",printer_display_name:"第一",
  printer_name:"Saved but offline",template_path:"template.xlsx",pdf_output_path:"",pdf_printer_exe:"SumatraPDF.exe",
  poll_seconds:3,max_pdf_pages:96,print_mode:"printer",auto_update_enabled:false,
};
const js = fs.readFileSync(path.join(__dirname,"../settings-ui/settings.js"),"utf8");

async function harness({updateResult="staged", confirm=true, loadError=null, holdUpdate=false}={}) {
  const nodes = new Map();
  const calls = [];
  let interval;
  let releaseUpdate;
  const result = holdUpdate ? new Promise(resolve => {releaseUpdate=resolve;}) : updateResult;
  const invoke = async (name, args) => {
    calls.push({name, args});
    switch(name) {
      case "load_settings":return {config,startup:true,version:"0.5.104",load_error:loadError};
      case "list_printers":return ["Shop printer"];
      case "start_update":return result;
      case "update_progress":return {stage:"verifying",percent:75,message:"Đã xác minh SHA-256"};
      case "check_connection":return "Mock connection OK";
    }
  };
  const create = () => ({
    value:"", checked:false, children:[], disabled:false, hidden:true, textContent:"",
    classList:{toggle(){}}, listeners:{},
    addEventListener(name,fn){this.listeners[name]=fn},
    append(child){this.children.push(child)},
    replaceChildren(){this.children=[]},
  });
  const element = id => {
    if(!nodes.has(id))nodes.set(id,create());
    return nodes.get(id);
  };
  const document = {getElementById:element, querySelectorAll:()=>[], createElement:create};
  const window = {__TAURI__:{core:{invoke}},confirm:()=>confirm,setInterval(fn){interval=fn}};
  await vm.runInNewContext(js,{document,window});
  return {element,calls,tick:()=>interval?.(),releaseUpdate};
}

test("loads the saved printer even when offline, preserves legacy mode and previous settings", async () => {
  const {element,calls} = await harness();
  assert.equal(element("version").textContent,"fp0.5.104");
  assert.equal(element("printer_name").value,"Saved but offline");
  assert.ok(element("printer_name").children.some(x=>x.value==="Shop printer"));
  assert.equal(element("print_mode").value,"printer");
  await element("settings").listeners.submit({preventDefault(){}});
  const request = calls.find(x=>x.name==="store_settings").args;
  assert.equal(request.config.print_mode,"printer");
  assert.equal(request.config.auto_update_enabled,false);
  assert.equal(request.launchAtLogin,true);
  assert.equal(request.config.agent_token,"mock-secret");
  await element("connection").listeners.click();
  assert.equal(calls.find(x=>x.name==="check_connection").args.token,"mock-secret");
});

test("update requires confirmation and does not use dirty configuration", async () => {
  const first = await harness({confirm:false});
  await first.element("update").listeners.click();
  assert.ok(!first.calls.some(x=>x.name==="start_update"));
  const next = await harness();
  next.element("printer_display_name").value="Not saved";
  await next.element("update").listeners.click();
  assert.ok(!next.calls.some(x=>x.name==="start_update"));
  assert.match(next.element("notice").textContent, /lưu cấu hình/);
});

test("button stages once and only then offers graceful Settings close", async () => {
  const {element,calls,tick,releaseUpdate}=await harness({holdUpdate:true});
  const first = element("update").listeners.click();
  const second = element("update").listeners.click();
  assert.equal(element("finish").hidden,true);
  await tick();
  assert.equal(element("progress").value,75);
  releaseUpdate("staged");
  await Promise.all([first,second]);
  assert.equal(calls.filter(x=>x.name==="start_update").length,1);
  assert.equal(element("finish").hidden,false);
  assert.equal(calls.filter(x=>x.name==="close_settings").length,0);
  await element("finish").listeners.click();
  assert.equal(calls.filter(x=>x.name==="close_settings").length,1);
});

test("busy or current update never prompts to close", async () => {
  for(const result of ["busy","up-to-date"]){
    const {element}=await harness({updateResult:result});
    await element("update").listeners.click();
    assert.equal(element("finish").hidden,true);
    assert.equal(element("update").disabled,false);
  }
});

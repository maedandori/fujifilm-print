"use strict";
const element = id => document.getElementById(id);
const invoke = (...args) => window.__TAURI__.core.invoke(...args);
const textFields = ["api_base_url", "agent_token", "printer_display_name", "template_path", "pdf_output_path", "pdf_printer_exe"];
const pathFields = {xlsx:"template_path", folder:"pdf_output_path", exe:"pdf_printer_exe"};
const progress = element("progress");
const update = element("update");
const finish = element("finish");
const notice = element("notice");
let busy = false;
let staged = false;
let localOutcome = null;
let saved = "";
let loadBlocked = false;

function payload() {
  return {
    config: {
      ...Object.fromEntries(textFields.map(name => [name, element(name).value.trim()])),
      printer_name: element("printer_name").value,
      print_mode: element("print_mode").value,
      poll_seconds: Number(element("poll_seconds").value),
      max_pdf_pages: Number(element("max_pdf_pages").value),
      auto_update_enabled: element("auto_update_enabled").checked,
    },
    launchAtLogin: element("launch_at_login").checked,
  };
}

function setPrinterNames(list, selected) {
  const select = element("printer_name");
  select.replaceChildren();
  for (const name of new Set(["", ...list, selected])) {
    const option = document.createElement("option");
    option.value = name;
    option.textContent = name || "Máy in mặc định Windows / 既定のプリンター";
    select.append(option);
  }
  select.value = selected;
}

function tell(message, fail = false) {
  notice.textContent = String(message);
  notice.classList.toggle("error", fail);
}
async function runButton(button, task) {
  button.disabled = true;
  try { return await task(); } catch (error) { tell(error, true); }
  finally { button.disabled = false; }
}
async function refreshPrinters() {
  await runButton(element("refresh"), async () => {
    const result = await invoke("list_printers");
    setPrinterNames(result, element("printer_name").value);
  });
}

async function showProgress() {
  try {
    const data = await invoke("update_progress");
    if (!data || localOutcome) return;
    progress.hidden = false;
    progress.value = data.percent;
    element("updateStatus").textContent = data.message + " (" + data.percent + "%)";
  } catch (_) {
    // The uploader may be replacing the progress file right now; do not invent progress.
  }
}

async function beginUpdate() {
  if (busy || staged) return;
  if (JSON.stringify(payload()) !== saved) {
    tell("Hãy lưu cấu hình hoặc hoàn tác thay đổi trước khi cập nhật.", true);
    return;
  }
  if (!window.confirm("Kiểm tra bản mới và tải gói cập nhật nếu có? Bạn sẽ tự đóng Settings sau khi gói được xác minh.")) return;
  busy = true;
  update.disabled = true;
  element("fields").disabled = true;
  localOutcome = null;
  element("updateStatus").textContent = "Đang kiểm tra cập nhật…";
  try {
    const result = await invoke("start_update");
    if (result === "staged") {
      staged = true;
      localOutcome = "Gói đã xác minh. Đóng Settings để cài đặt sau lệnh in đang chạy.";
      finish.hidden = false;
    } else {
      localOutcome = result === "busy" ? "Đang có một lần cập nhật khác. Hãy thử lại sau." : "Đã là phiên bản mới nhất.";
    }
  } catch (error) {
    localOutcome = String(error);
  } finally {
    element("updateStatus").textContent = localOutcome;
    if (!staged) element("fields").disabled = loadBlocked;
    busy = false;
    update.disabled = staged;
  }
}

element("settings").addEventListener("submit", async event => {
  event.preventDefault();
  const next = payload();
  await runButton(element("save"), async () => {
    await invoke("store_settings", next);
    saved = JSON.stringify(next);
    localOutcome = null;
    tell("Đã lưu cấu hình. Hãy khởi động lại Agent để áp dụng.");
  });
});
element("refresh").addEventListener("click", refreshPrinters);
element("connection").addEventListener("click", () => runButton(element("connection"), async () => {
  tell(await invoke("check_connection", {url:element("api_base_url").value, token:element("agent_token").value}));
}));
for (const button of document.querySelectorAll("[data-browse]")) {
  button.addEventListener("click", () => runButton(button, async () => {
    const kind = button.dataset.browse;
    const result = await invoke("browse_path", {kind});
    if (result) element(pathFields[kind]).value = result;
  }));
}
update.addEventListener("click", beginUpdate);
finish.addEventListener("click", () => runButton(finish, () => invoke("close_settings")));

(async () => {
  try {
    const {config,startup,version,load_error} = await invoke("load_settings");
    element("version").textContent = "fp" + version;
    for (const name of [...textFields, "poll_seconds", "max_pdf_pages", "print_mode"]) element(name).value = config[name];
    element("auto_update_enabled").checked = config.auto_update_enabled;
    element("launch_at_login").checked = startup;
    setPrinterNames([], config.printer_name);
    saved = JSON.stringify(payload());
    if (load_error) {
      loadBlocked = true;
      tell("Không thể đọc config.ini. Cấu hình cũ không bị thay đổi. " + load_error, true);
    } else {
      element("fields").disabled = false;
      update.disabled = false;
      void refreshPrinters();
    }
    void showProgress();
    window.setInterval(showProgress, 750);
    await invoke("settings_ready");
  } catch (error) {
    tell(error, true);
  }
})();

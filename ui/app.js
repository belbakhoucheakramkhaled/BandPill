"use strict";

const $ = id => document.getElementById(id);
const all = selector => document.querySelectorAll(selector);
const post = (action, value) => window.ipc.postMessage(JSON.stringify({ action, value }));
const text = (id, value) => {
  if ($(id).textContent !== value) $(id).textContent = value;
};
const dialog = document.querySelector("dialog");
const menu = $("menu");
let current, feedbackTimer, menuTarget;
let sortKey = "speed", descending = true;
const icons = new Map();
const rows = new Map();

function confirmAction(title, detail, label, action, value) {
  text("confirm-title", title);
  text("confirm-detail", detail);
  text("confirm", label);
  dialog.returnValue = "";
  dialog.onclose = () => {
    if (dialog.returnValue === "ok") post(action, value);
  };
  dialog.showModal();
}

function feedback(message) {
  clearTimeout(feedbackTimer);
  $("feedback").querySelector("span").textContent = message;
  $("feedback").hidden = false;
  feedbackTimer = setTimeout(() => $("feedback").hidden = true, 6500);
}

window.dismissOverlays = () => {
  menu.hidePopover();
  if (dialog.open) dialog.close("cancel");
  hoverX = null;
  $("sample").hidden = true;
};

function showTab(tab) {
  window.dismissOverlays();
  for (const section of all("main > section")) section.hidden = section.id !== tab;
  for (const button of all("[data-tab]")) {
    if (button.dataset.tab === tab) button.setAttribute("aria-current", "page");
    else button.removeAttribute("aria-current");
  }
}

const plot = document.querySelector(".chart");
let hoverX;
function showSample() {
  const tip = $("sample");
  tip.hidden = true;
  if (hoverX == null || current?.tab !== "overview") return;
  const age = (1 - hoverX / plot.clientWidth) * 60;
  const sample = current.usage.samples.findLast(pair => Math.abs(pair[2] - age) <= .55);
  if (!sample) return;
  const rate = n => n < 1024 ? Math.round(n) + " B/s" : n < 1048576 ?
    (n / 1024).toFixed(1) + " KB/s" : (n / 1048576).toFixed(1) + " MB/s";
  const seconds = Math.round(sample[2]);
  tip.textContent = (seconds ? seconds + " s ago" : "Now") + "\n↓ " + rate(sample[0]) + "\n↑ " + rate(sample[1]);
  tip.hidden = false;
  const inset = plot.getBoundingClientRect().left - tip.offsetParent.getBoundingClientRect().left;
  tip.style.left = (hoverX + inset + (hoverX > plot.clientWidth / 2 ? -tip.offsetWidth - 10 : 14)) + "px";
}
plot.onpointermove = e => {
  hoverX = e.clientX - plot.getBoundingClientRect().left;
  showSample();
};
plot.onpointerleave = () => { hoverX = null; showSample(); };

function chart(samples) {
  const peak = samples.reduce((max, [down, up]) => Math.max(max, down, up), 1);
  // Position each sample by elapsed time and leave gaps during sleep or delayed polls.
  for (const [index, id] of ["down-line", "up-line"].entries()) {
    let path = "", area = "", start, lastX;
    for (const pair of samples) {
      const x = Math.round(600 - pair[2] * 10);
      if (lastX == null || x - lastX > 25) {
        if (lastX != null) area += "V99H" + start + "Z";
        start = x;
        area += "M" + x + " 99";
        path += "M";
      } else path += "L";
      const point = x + " " + (99 - pair[index] * 94 / peak).toFixed(1);
      path += point;
      area += "L" + point;
      lastX = x;
    }
    $(id).setAttribute("d", path);
    if (!index) $("fill").setAttribute("d", area ? area + "V99H" + start + "Z" : "");
  }
  showSample();
}

// Native icon pixels are premultiplied BGRA. Canvas expects straight RGBA.
function iconUrl([width, height, encoded]) {
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const ctx = canvas.getContext("2d");
  const pixels = ctx.createImageData(width, height);
  const raw = atob(encoded);
  for (let i = 0; i < raw.length; i += 4) {
    const alpha = raw.charCodeAt(i + 3);
    if (!alpha) continue;
    for (let k = 0; k < 3; k++) pixels.data[i + k] = raw.charCodeAt(i + 2 - k) * 255 / alpha;
    pixels.data[i + 3] = alpha;
  }
  ctx.putImageData(pixels, 0, 0);
  return canvas.toDataURL();
}

function appRow(app) {
  let row = rows.get(app.name);
  if (!row) {
    row = $("row").content.firstElementChild.cloneNode(true);
    rows.set(app.name, row);
    row.querySelector(".name").textContent = app.name;
    row.querySelector(".name").title = app.name;
    row.querySelector(".actions").onclick = event => openMenu(event.currentTarget, app.name);
  }
  const placeholder = row.querySelector(".application svg");
  if (placeholder && icons.has(app.name)) {
    const img = new Image();
    img.alt = "";
    img.src = icons.get(app.name);
    placeholder.replaceWith(img);
  }
  const busy = current.pending.includes("net:" + app.name.toLowerCase());
  row.querySelector(".state").textContent = busy ? "Updating…" : app.blocked ? "Blocked" :
    app.automatic ? "Paused" : app.cut ? "Offline" : "";
  const speed = row.querySelector(".speed");
  speed.textContent = app.speed > 0 ? app.rate : "Idle";
  speed.classList.toggle("idle", !app.speed);
  row.querySelector(".total").textContent = app.total;
  row.querySelector(".bar i").style.width = app.percent + "%";
  const button = row.querySelector(".actions");
  button.disabled = app.critical || busy;
  button.querySelector("use").setAttribute("href", app.critical ? "#lock" : "#more");
  button.title = app.critical ? "Protected system process" : "Actions for " + app.name;
  button.setAttribute("aria-label", button.title);
  return row;
}

function renderApps(force = false) {
  if (current.tab !== "overview") return;
  const query = $("query").value.toLowerCase().trim();
  const apps = current.apps.filter(app => app.name.toLowerCase().includes(query));
  apps.sort((a, b) => {
    const diff = sortKey === "name" ? a.name.localeCompare(b.name) : a[sortKey] - b[sortKey];
    return (descending ? -diff : diff) || b.day - a.day || a.name.localeCompare(b.name);
  });
  const body = $("rows");
  const hold = !force && (body.matches(":hover, :focus-within") || menu.matches(":popover-open"));
  // Live figures keep changing. Only hold the order while targeting a row.
  const top = current.limit > 0 ? apps.slice(0, current.limit) : apps;
  if (hold && body.childElementCount) {
    for (const app of apps) if (rows.has(app.name)) appRow(app);
    return;
  }
  const visible = new Set(top.map(app => app.name));
  for (const [name, row] of rows) {
    if (!visible.has(name)) {
      row.remove();
      rows.delete(name);
    }
  }
  top.forEach((app, i) => {
    const row = appRow(app);
    if (body.children[i] !== row) body.insertBefore(row, body.children[i] || null);
  });
  $("empty").hidden = top.length > 0;
  if (!top.length) {
    text("empty-title", query ? "No matching applications" : "No network activity yet");
    text("empty-detail", query ? "Try another app name." : "Apps appear here when they use the network.");
  }
  const count = top.length < apps.length ? top.length + " of " + apps.length : apps.length;
  text("count", count + (apps.length === 1 ? " application" : " applications"));
  for (const button of all("[data-sort]")) {
    const th = button.parentElement;
    if (button.dataset.sort === sortKey) th.setAttribute("aria-sort", descending ? "descending" : "ascending");
    else th.removeAttribute("aria-sort");
  }
}

function overview(data) {
  const usage = data.usage;
  if ($("today").textContent !== usage.today) {
    const [, number, unit] = /^(.*?)( *[GM]B)$/.exec(usage.today);
    const small = document.createElement("small");
    small.textContent = unit;
    $("today").replaceChildren(number, small);
  }
  for (const key of ["received", "sent", "download", "upload"]) text(key, usage[key]);
  chart(usage.samples);
  $("alert").hidden = !data.alert;
  if (data.alert) {
    const { name, mb, speed, critical } = data.alert;
    const description = name + " downloaded " + mb.toFixed(1) + " MB at " + speed;
    text("alert-text", description);
    $("alert-text").title = description;
    $("stop").hidden = critical;
  }
  $("unblock-all").hidden = !data.blocked;
  $("limit").value = String(data.limit);
  text("mode", data.allAdapters ? "All adapters" : "Physical adapters only");
  text("network", data.network);
  $("network").title = data.network;
  $("network-icon").setAttribute("href", data.network === "Offline" ? "#offline" :
    /wi-?fi|wireless/i.test(data.adapter) ? "#wifi" : "#monitor");
  for (const app of data.apps) if (app.icon) icons.set(app.name, iconUrl(app.icon));
  renderApps();
}

function openMenu(button, name) {
  const app = current.apps.find(item => item.name === name);
  if (!app || app.critical) return;
  menuTarget = app;
  const choices = app.blocked ? ["unblockApp"] :
    [app.cut ? "restoreAppNetwork" : "cutAppNetwork", "killApp", "stopAndBlockApp"];
  for (const item of all("[data-command]")) item.hidden = !choices.includes(item.dataset.command);
  button.setAttribute("aria-expanded", "true");
  menu.showPopover();
  const rect = button.getBoundingClientRect();
  menu.style.left = Math.max(6, rect.right - menu.offsetWidth) + "px";
  const y = rect.bottom + menu.offsetHeight + 8 < innerHeight ? rect.bottom + 4 : rect.top - menu.offsetHeight - 4;
  menu.style.top = Math.max(6, y) + "px";
  menu.querySelector("button:not([hidden])").focus();
}

menu.addEventListener("beforetoggle", event => {
  if (event.newState === "closed") {
    document.querySelector(".actions[aria-expanded]")?.removeAttribute("aria-expanded");
  }
});
menu.addEventListener("keydown", event => {
  if (event.key === "Escape") {
    event.preventDefault();
    menu.hidePopover();
    rows.get(menuTarget.name)?.querySelector(".actions").focus();
  } else if (["ArrowDown", "ArrowUp"].includes(event.key)) {
    event.preventDefault();
    const items = [...menu.querySelectorAll("button:not([hidden])")];
    const delta = event.key === "ArrowDown" ? 1 : -1;
    items[(items.indexOf(document.activeElement) + delta + items.length) % items.length].focus();
  }
});
for (const button of all("[data-command]")) {
  button.onclick = () => {
    menu.hidePopover();
    const { name } = menuTarget;
    const command = button.dataset.command;
    if (command === "killApp") {
      confirmAction("End " + name + "?", "This closes the app. Unsaved work may be lost.", "End task", command, name);
    } else if (command === "stopAndBlockApp") {
      confirmAction("Block " + name + "?", "BandPill will close this app and stop it whenever it restarts until you unblock it. Unsaved work may be lost.", "Stop and block", command, name);
    } else post(command, name);
  };
}
window.addEventListener("resize", () => menu.hidePopover());
$("scroll").addEventListener("scroll", () => menu.hidePopover());
$("rows").addEventListener("mouseleave", () => renderApps());
$("reset-today").onclick = () => confirmAction("Reset today's usage?",
  "This clears today's totals and per-app usage. Tracking will continue from zero.", "Reset", "resetToday");
$("unblock-all").onclick = () => confirmAction("Unblock all apps?",
  "All blocked apps will be allowed to run again.", "Unblock all", "unblockAll");
$("stop").onclick = () => confirmAction("End " + current.alert.name + "?",
  "This stops the download and closes the process. Unsaved work may be lost.", "End process", "killProcess", current.alert.pid);
$("snooze").onclick = () => post("snoozeAlert", current.alert.pid);
$("query").oninput = () => {
  $("scroll").scrollTop = 0;
  renderApps(true);
};
for (const button of all("[data-sort]")) {
  button.onclick = () => {
    const key = button.dataset.sort;
    descending = sortKey === key ? !descending : key !== "name";
    sortKey = key;
    $("scroll").scrollTop = 0;
    renderApps(true);
  };
}

function setSwitch(id, checked) {
  $(id).setAttribute("aria-checked", checked);
  $(id).title = checked ? "On" : "Off";
}

const targetRows = new Map();
let selectedOnly = false;

function renderTargets() {
  const { targets } = current.saver;
  const list = $("targets");
  const query = $("target-query").value.trim().toLowerCase();
  const running = targets.filter(app => app.running).length;
  const selected = targets.filter(app => app.selected).length;
  text("running-apps", "Running (" + running + ")");
  text("selected-apps", "Selected (" + selected + ")");

  // Key rows by app so a process starting or exiting cannot retarget a checkbox.
  const names = new Set(targets.map(app => app.name));
  for (const [name, row] of targetRows) {
    if (!names.has(name)) {
      row.remove();
      targetRows.delete(name);
    }
  }
  let matches = 0;
  targets.forEach(({ name, exes, running, selected }, index) => {
    let row = targetRows.get(name);
    if (!row) {
      row = document.createElement("label");
      const box = document.createElement("input");
      box.type = "checkbox";
      box.onchange = () => post("toggleAutoCutApp", name);
      const title = document.createElement("span");
      title.textContent = name;
      row.append(box, title, document.createElement("small"));
      targetRows.set(name, row);
    }
    if (list.children[index] !== row) list.insertBefore(row, list.children[index] || null);
    const match = exes.find(exe => exe.toLowerCase().includes(query));
    const nameMatch = name.toLowerCase().includes(query);
    row.hidden = !(selectedOnly ? selected : running) || !(nameMatch || match);
    row.firstElementChild.checked = selected;
    row.title = [name, ...exes].join("\n");
    const detail = !running ? "Not running" : !nameMatch && match ? match : "";
    if (row.lastElementChild.textContent !== detail) row.lastElementChild.textContent = detail;
    if (!row.hidden) matches++;
  });
  list.hidden = !matches;
  $("target-empty").hidden = !!matches;
  if (!matches) {
    const scanning = !selectedOnly && !running && current.pending.includes("running_apps");
    text("target-empty", scanning ? "Looking for running apps…" : query ? "No matching apps" :
      selectedOnly ? "Select apps from the Running list to see them here." : "No running apps available");
  }
}

function filterTargets(selected) {
  selectedOnly = selected;
  $("running-apps").setAttribute("aria-pressed", !selected);
  $("selected-apps").setAttribute("aria-pressed", selected);
  $("targets").scrollTop = 0;
  renderTargets();
}
$("running-apps").onclick = () => filterTargets(false);
$("selected-apps").onclick = () => filterTargets(true);
$("target-query").oninput = () => filterTargets(selectedOnly);

function dataSaver({ saver, pending, admin, network }) {
  const count = [saver.peersOff, saver.metered, saver.restricted].filter(Boolean).length;
  text("protections", count + " of 3 active");
  const busy = pending.some(op => op.startsWith("ds:"));
  $("apply").disabled = busy;
  text("apply", busy ? "Applying…" : count === 3 ? "Reapply protections" : "Apply all protections");
  text("peer-status", saver.peersOff ? "Update sharing is inactive." : "Stop sharing Windows updates with other PCs.");
  text("peers", saver.peersOff ? "Keep sharing off" : "Stop uploads");
  $("peers").disabled = busy;
  text("metered-text", network + (saver.metered ? " · Metered" : " · Unrestricted"));
  text("metered", saver.metered ? "Set as unmetered" : "Set as metered");
  $("metered").disabled = busy || network === "Offline";
  text("bits-text", saver.bits + (saver.restricted ? "" : " · Stop transfers and set startup to manual."));
  text("bits", saver.restricted ? "Restricted" : "Restrict BITS");
  $("bits").disabled = busy || saver.restricted;
  setSwitch("auto", saver.autoCut);
  $("auto").disabled = !admin && !saver.autoCut;
  $("delay").value = String(saver.delay);
  renderTargets();
}

function settings(config) {
  for (const key of ["pill", "alerts", "autostart"]) setSwitch(key, config[key]);
  $("units").value = config.units;
  $("threshold").value = String(config.threshold);
  $("threshold").disabled = !config.alerts;
  $("adapters").value = config.mode;
  text("window", "Notify me when an app reaches the threshold within " + config.window + " seconds.");
}

for (const button of all("[data-tab]")) button.onclick = () => post("switchTab", button.dataset.tab);
for (const button of all("[data-action]")) button.onclick = () => post(button.dataset.action);
for (const [id, action] of Object.entries({ pill: "togglePill", auto: "toggleAutoCutMaster", autostart: "toggleAutostart" })) {
  $(id).onclick = () => post(action, $(id).getAttribute("aria-checked") !== "true");
}
$("alerts").onclick = () => post("toggleAlertEnabled");
$("limit").onchange = () => post("setTopAppsLimit", Number($("limit").value));
$("delay").onchange = () => post("setAutoCutInactiveSec", Number($("delay").value));
$("threshold").onchange = () => post("setAlertThreshold", Number($("threshold").value));
$("units").onchange = () => post("setUnitMode", $("units").value);
$("adapters").onchange = () => post("setTrackMode", $("adapters").value);
$("feedback").querySelector("button").onclick = () => $("feedback").hidden = true;

document.addEventListener("keydown", event => {
  if (event.defaultPrevented || dialog.open || menu.matches(":popover-open")) return;
  const search = document.querySelector("main > section:not([hidden]) input[type=search]");
  if (event.ctrlKey && event.key.toLowerCase() === "f" && search) {
    event.preventDefault();
    search.select();
  }
  if (event.key === "Escape") {
    if (document.activeElement === search && search.value) return;
    if (!$("feedback").hidden) $("feedback").hidden = true;
    else post("close");
  }
});

window.receive = data => {
  if (current?.tab !== data.tab) showTab(data.tab);
  current = data;
  for (const button of all(".admin-only-action")) button.hidden = data.admin;
  if (data.feedback) feedback(data.feedback);
  switch (data.tab) {
    case "overview": overview(data); break;
    case "dataSaver": dataSaver(data); break;
    case "settings": settings(data.settings); break;
    case "about":
      text("version", "Version " + data.version);
      text("access", data.admin ? "Administrator" : "Standard user");
      text("active", data.network);
      text("directory", data.directory);
      break;
  }
};

post("ready");

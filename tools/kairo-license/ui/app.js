"use strict";

const invoke = window.__TAURI__.core.invoke;
const $ = (id) => document.getElementById(id);
const state = { data: null, replacing: null, toastTimer: 0 };
const rows = $("licenseRows");
const dialog = $("licenseDialog");

function text(tag, className, value) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  node.textContent = value;
  return node;
}

function shortNumber(value) {
  return new Intl.NumberFormat(undefined, { notation: "compact", maximumFractionDigits: 1 }).format(Number(value) || 0);
}

function dateLabel(value, style = "long") {
  if (!value) return "No expiry";
  const parts = value.split("-").map(Number);
  if (parts.length !== 3 || parts.some(Number.isNaN)) return value;
  const date = new Date(Date.UTC(parts[0], parts[1] - 1, parts[2], 12));
  return new Intl.DateTimeFormat(undefined, style === "short"
    ? { month: "short", day: "numeric", timeZone: "UTC" }
    : { year: "numeric", month: "short", day: "numeric", timeZone: "UTC" }).format(date);
}

function dayNumber(value) {
  const [year, month, day] = value.split("-").map(Number);
  return Math.floor(Date.UTC(year, month - 1, day) / 86400000);
}

function licenseStatus(license) {
  if (license.revoked) return ["revoked", "Revoked"];
  if (!license.expires) return ["active", "No expiry"];
  const left = dayNumber(license.expires) - dayNumber(state.data.today);
  if (left < 0) return ["expired", "Expired"];
  if (left <= 14) return ["soon", `Expires in ${left} ${left === 1 ? "day" : "days"}`];
  return ["active", "Active"];
}

function toast(message) {
  const node = $("toast");
  node.textContent = message;
  node.classList.add("show");
  clearTimeout(state.toastTimer);
  state.toastTimer = setTimeout(() => node.classList.remove("show"), 2400);
}

function setLoading(loading) {
  $("stats").setAttribute("aria-busy", String(loading));
  $("refreshBtn").disabled = loading;
  $("newKeyBtn").disabled = loading || !state.data?.signingKeyReady;
  if (loading) $("rowCount").textContent = "Reading the local ledger…";
}

async function refresh() {
  setLoading(true);
  try {
    state.data = await invoke("admin_data");
    render(state.data);
  } catch (error) {
    $("rowCount").textContent = "Could not read the local ledger.";
    $("licenseRows").replaceChildren();
    $("signerStatus").textContent = "Dashboard could not load";
    toast(String(error));
  } finally {
    setLoading(false);
  }
}

function render(data) {
  $("todayLabel").textContent = dateLabel(data.today);
  $("navCount").textContent = String(data.totalKeys);
  $("activeKeys").textContent = data.activeKeys.toLocaleString();
  $("activeKeysFoot").textContent = `of ${data.totalKeys.toLocaleString()} issued`;
  $("installations").textContent = data.usageConnected ? data.installations.toLocaleString() : "—";
  $("installationsFoot").textContent = data.usageConnected
    ? `${data.active30Days.toLocaleString()} seen in 30 days`
    : "Usage service not connected";
  $("active7").textContent = data.usageConnected ? data.active7Days.toLocaleString() : "—";
  $("sharing").textContent = data.usageConnected ? data.sharingInstallations.toLocaleString() : "—";
  $("activityTotal").textContent = data.usageConnected ? shortNumber(data.searches) : "—";
  $("usageFoot").textContent = data.usageMessage;
  $("chartNote").textContent = data.usageConnected
    ? data.sharingInstallations ? "Opt-in installations only" : "No shared counts yet"
    : "Usage service not connected";
  $("signerStatus").textContent = data.signingKeyReady
    ? "Signing key ready on this PC"
    : "Signing key not found · run kairo-license keygen";
  $("newKeyBtn").disabled = !data.signingKeyReady;

  renderPlanOptions(data.plans);
  renderPlanBreakdown(data);
  renderChart(data);
  renderLicenseRows();
}

function renderPlanOptions(plans) {
  const filter = $("planFilter");
  const previous = filter.value || "all";
  filter.replaceChildren(new Option("All plans", "all"));
  const planInput = $("licensePlan");
  planInput.replaceChildren();
  for (const [id, name] of plans) {
    filter.add(new Option(name, id));
    planInput.add(new Option(name, id));
  }
  filter.value = plans.some(([id]) => id === previous) ? previous : "all";
  if (plans.some(([id]) => id === "plus")) planInput.value = "plus";
}

function renderPlanBreakdown(data) {
  const target = $("planBreakdown");
  target.replaceChildren();
  $("planTotal").textContent = `${data.totalKeys} total`;
  const counts = new Map(data.plans.map(([id, name]) => [id, { name, count: 0 }]));
  for (const license of data.licenses) {
    const row = counts.get(license.plan);
    if (row) row.count += 1;
  }
  const max = Math.max(1, ...[...counts.values()].map((row) => row.count));
  for (const [id, row] of counts) {
    const line = document.createElement("div");
    line.className = "plan-row";
    line.append(text("span", null, row.name));
    const meter = svgNode("svg", { viewBox: "0 0 100 5", class: "plan-meter", role: "img", "aria-label": `${row.count} ${row.name} licenses` });
    meter.append(svgNode("rect", { x: 0, y: 0, width: 100, height: 5, rx: 2, class: "plan-meter-bg" }));
    meter.append(svgNode("rect", { x: 0, y: 0, width: (row.count / max) * 100, height: 5, rx: 2, class: "plan-meter-fill" }));
    line.append(meter, text("span", "plan-count", String(row.count)));
    target.append(line);
  }
}

function svgNode(name, attributes = {}) {
  const node = document.createElementNS("http://www.w3.org/2000/svg", name);
  for (const [key, value] of Object.entries(attributes)) node.setAttribute(key, String(value));
  return node;
}

function renderChart(data) {
  const svg = $("activityChart");
  svg.replaceChildren();
  const weeks = data.weeks.slice(-4);
  const chartTop = 12;
  const chartBottom = 128;
  const chartHeight = chartBottom - chartTop;
  const max = Math.max(1, ...weeks.flatMap((week) => [week.searches, week.questions]));
  for (const y of [chartTop, chartTop + chartHeight / 2, chartBottom]) {
    svg.append(svgNode("line", { x1: 12, x2: 708, y1: y, y2: y, class: "grid-line" }));
  }
  if (!weeks.length) return;
  const slot = 696 / weeks.length;
  const barWidth = Math.min(23, slot * .2);
  weeks.forEach((week, index) => {
    const center = 12 + slot * (index + .5);
    const qHeight = week.questions ? Math.max(2, (week.questions / max) * chartHeight) : 0;
    const sHeight = week.searches ? Math.max(2, (week.searches / max) * chartHeight) : 0;
    const question = svgNode("rect", {
      x: center - barWidth - 2,
      y: chartBottom - qHeight,
      width: barWidth,
      height: qHeight,
      rx: 2,
      class: "bar-question",
      "aria-label": `${week.questions} questions`,
    });
    const searches = svgNode("rect", {
      x: center + 2,
      y: chartBottom - sHeight,
      width: barWidth,
      height: sHeight,
      rx: 2,
      class: "bar-search",
      "aria-label": `${week.searches} searches`,
    });
    const label = svgNode("text", { x: center, y: 151, "text-anchor": "middle", class: "chart-label" });
    label.textContent = dateLabel(week.week, "short");
    const title = svgNode("title");
    title.textContent = `${dateLabel(week.week)} · ${week.searches.toLocaleString()} searches · ${week.questions.toLocaleString()} questions`;
    searches.append(title);
    svg.append(question, searches, label);
  });
}

function renderLicenseRows() {
  if (!state.data) return;
  const query = $("licenseSearch").value.trim().toLowerCase();
  const plan = $("planFilter").value;
  const filtered = state.data.licenses.filter((license) => {
    const matchesText = !query || [license.licensee, license.email, license.id].some((part) => String(part || "").toLowerCase().includes(query));
    return matchesText && (plan === "all" || license.plan === plan);
  });
  rows.replaceChildren();
  $("emptyState").hidden = filtered.length !== 0;
  for (const license of filtered) {
    const tr = document.createElement("tr");
    const name = document.createElement("td");
    name.className = "name-cell";
    name.append(text("div", "name-primary", license.licensee || "Unnamed license"));
    name.append(text("div", "name-meta", license.email || license.id));
    const planCell = text("td", null, dataPlan(license.plan));
    const tag = document.createElement("span");
    tag.className = "plan-tag";
    tag.textContent = dataPlan(license.plan);
    planCell.replaceChildren(tag);
    const [statusClass, statusLabel] = licenseStatus(license);
    const status = text("span", `status ${statusClass}`, statusLabel);
    const statusCell = document.createElement("td");
    statusCell.append(status);
    const expiry = text("td", license.expires ? null : "cell-muted", license.expires ? dateLabel(license.expires) : "No expiry");
    const installs = text("td", "numeric", license.installs.toLocaleString());
    const searches = text("td", "numeric", state.data.usageConnected ? shortNumber(license.searches) : "—");
    const seen = text("td", "cell-muted", license.lastSeen ? dateLabel(license.lastSeen, "short") : "—");
    const action = document.createElement("td");
    const button = text("button", "manage-btn", "Manage");
    button.type = "button";
    button.dataset.licenseId = license.id;
    button.disabled = license.revoked || !state.data.signingKeyReady;
    button.setAttribute("aria-label", `Change plan or expiry for ${license.licensee || license.id}`);
    action.append(button);
    tr.append(name, planCell, statusCell, expiry, installs, searches, seen, action);
    rows.append(tr);
  }
  $("rowCount").textContent = filtered.length === state.data.licenses.length
    ? `${filtered.length.toLocaleString()} ${filtered.length === 1 ? "license" : "licenses"}`
    : `${filtered.length.toLocaleString()} of ${state.data.licenses.length.toLocaleString()} licenses`;
}

function dataPlan(id) {
  return state.data.plans.find(([planId]) => planId === id)?.[1] || id;
}

function openLicenseDialog(license = null, reset = false) {
  state.replacing = license;
  $("licenseForm").reset();
  $("issueFields").hidden = false;
  $("issuedPanel").hidden = true;
  $("formActions").hidden = false;
  $("issuedActions").hidden = true;
  $("formError").hidden = true;
  $("resetRow").hidden = !license;
  $("replacementNotice").hidden = !license;
  $("resetUsage").checked = Boolean(license && reset);
  $("dialogEyebrow").textContent = license ? "Replacement key" : "New access";
  $("dialogTitle").textContent = license ? "Manage license" : "Create license";
  $("dialogCopy").textContent = license
    ? "Create a signed replacement. The old record will be marked revoked in your local ledger."
    : "A signed key is created locally and recorded in your license ledger.";
  $("submitLabel").textContent = license ? "Create replacement" : "Create license";
  $("licenseeInput").value = license?.licensee || "";
  $("emailInput").value = license?.email || "";
  $("licensePlan").value = license?.plan || (state.data.plans.some(([id]) => id === "plus") ? "plus" : state.data.plans[0]?.[0] || "");
  $("expiresInput").value = license?.expires || defaultExpiry();
  $("noExpiry").checked = Boolean(license && !license.expires);
  syncExpiry();
  dialog.showModal();
  $("licenseeInput").focus();
}

function defaultExpiry() {
  const date = new Date();
  date.setDate(date.getDate() + 90);
  return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, "0")}-${String(date.getDate()).padStart(2, "0")}`;
}

function syncExpiry() {
  $("expiresInput").disabled = $("noExpiry").checked;
  $("expiresInput").required = !$("noExpiry").checked;
}

async function submitLicense(event) {
  event.preventDefault();
  const form = $("licenseForm");
  if (!form.reportValidity()) return;
  const button = $("submitLicense");
  const label = $("submitLabel");
  const original = label.textContent;
  button.disabled = true;
  label.textContent = "Signing locally…";
  $("formError").hidden = true;
  const request = {
    licensee: $("licenseeInput").value,
    email: $("emailInput").value || null,
    plan: $("licensePlan").value,
    expires: $("expiresInput").value || null,
    noExpiry: $("noExpiry").checked,
    replacesId: state.replacing?.id || null,
    resetUsage: $("resetUsage").checked,
    signingPassword: $("signingPassword").value || null,
  };
  try {
    const issued = await invoke("create_license", { request });
    await refresh();
    $("issueFields").hidden = true;
    $("formActions").hidden = true;
    $("issuedPanel").hidden = false;
    $("issuedActions").hidden = false;
    $("issuedKey").value = issued.key;
    $("issuedCopy").textContent = issued.resetUsage
      ? "The replacement starts a fresh allowance cycle when the user activates it. Copy the key and deliver it to the licensee."
      : state.replacing
        ? "The replacement keeps the existing allowance cycle. Copy the key and deliver it to the licensee."
        : "Copy the key and deliver it to the licensee. It is also stored in the local ledger.";
    $("copyStatus").textContent = "";
    $("doneDialog").focus();
  } catch (error) {
    $("formError").textContent = String(error);
    $("formError").hidden = false;
  } finally {
    button.disabled = false;
    label.textContent = original;
  }
}

async function copyIssuedKey() {
  const key = $("issuedKey").value;
  try {
    await navigator.clipboard.writeText(key);
    $("copyStatus").textContent = "Copied to clipboard.";
  } catch {
    $("issuedKey").focus();
    $("issuedKey").select();
    $("copyStatus").textContent = "Clipboard access is unavailable. Press Ctrl+C to copy the selected key.";
  }
}

$("newKeyBtn").addEventListener("click", () => openLicenseDialog());
$("refreshBtn").addEventListener("click", refresh);
$("licenseSearch").addEventListener("input", renderLicenseRows);
$("planFilter").addEventListener("change", renderLicenseRows);
$("licenseRows").addEventListener("click", (event) => {
  const button = event.target.closest("button[data-license-id]");
  if (!button || button.disabled) return;
  const license = state.data.licenses.find((item) => item.id === button.dataset.licenseId);
  if (license) openLicenseDialog(license);
});
$("noExpiry").addEventListener("change", syncExpiry);
$("licenseForm").addEventListener("submit", submitLicense);
$("copyKey").addEventListener("click", copyIssuedKey);
$("closeDialog").addEventListener("click", () => dialog.close());
$("cancelDialog").addEventListener("click", () => dialog.close());
$("doneDialog").addEventListener("click", () => dialog.close());
$("licenseSearch").addEventListener("keydown", (event) => {
  if (event.key === "Escape") event.currentTarget.value = "";
});
document.addEventListener("keydown", (event) => {
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") {
    event.preventDefault();
    $("licenseSearch").focus();
  }
});
$("licenseDialog").addEventListener("close", () => {
  state.replacing = null;
  $("signingPassword").value = "";
  $("issuedKey").value = "";
});

refresh();

"use strict";
// All device and process names are inserted with textContent, never as HTML.
const $ = (id) => document.getElementById(id);
const HISTORY = 300;
const SVG = "http://www.w3.org/2000/svg";
const cards = new Map();
const series = new Map();
const sort = { key: "memory_bytes", dir: -1 };
let snapshot = null;
let token = sessionStorage.getItem("gpowl-token") || "";
let controller = null;

function el(tag, props = {}, ...children) {
  const node = document.createElement(tag);
  Object.assign(node, props);
  node.append(...children);
  return node;
}
function svg(tag, attrs) {
  const node = document.createElementNS(SVG, tag);
  for (const [k, v] of Object.entries(attrs)) node.setAttribute(k, v);
  return node;
}
const has = (v) => v !== null && v !== undefined;
const fmt = (v, unit, digits = 0) => (has(v) ? `${v.toFixed(digits)}${unit}` : "–");
const size = (v) => !has(v) ? "–" : v >= 2 ** 30 ? `${(v / 2 ** 30).toFixed(1)} GiB` : `${Math.round(v / 2 ** 20)} MiB`;
const memPercent = (g) => has(g.memory_used) && g.memory_total ? Math.min(100, (g.memory_used / g.memory_total) * 100) : null;

function dial(label, extra) {
  const root = svg("svg", { viewBox: "0 0 128 128", class: `dial ${extra}`, role: "img" });
  const ring = { cx: 64, cy: 64, r: 54 };
  const value = svg("circle", { ...ring, class: "value", pathLength: 100, "stroke-dasharray": "0 100", transform: "rotate(-90 64 64)" });
  const number = svg("text", { x: 64, y: 68 });
  const name = svg("text", { x: 64, y: 86, class: "name" });
  name.textContent = label;
  root.append(svg("circle", { ...ring, class: "track" }), value, number, name);
  return {
    root,
    set(percent) {
      value.setAttribute("stroke-dasharray", `${percent || 0} 100`);
      number.textContent = fmt(percent, "%");
      root.setAttribute("aria-label", `${label}: ${fmt(percent, " percent")}`);
    },
  };
}

function createCard() {
  const title = el("h2");
  const sub = el("p", { className: "sub" });
  const util = dial("GPU", "util");
  const mem = dial("Memory", "mem");
  const stats = el("dl");
  const canvas = el("canvas");
  canvas.setAttribute("role", "img");
  canvas.setAttribute("aria-label", "Recent GPU and memory use");
  const legend = el("div", { className: "legend" }, el("span", { textContent: "GPU use" }), el("span", { textContent: "Memory use" }));
  const root = el("article", { className: "gpu" }, title, sub,
    el("div", { className: "top" }, el("div", { className: "dials" }, util.root, mem.root), stats), canvas, legend);
  return { root, title, sub, util, mem, stats, canvas };
}

function updateCard(card, gpu, index) {
  card.title.textContent = `${index}  ${gpu.name}`;
  card.sub.textContent = `${gpu.vendor.toUpperCase()} via ${gpu.backend}${gpu.driver ? `, driver ${gpu.driver}` : ""}`;
  card.util.set(gpu.utilization);
  card.mem.set(memPercent(gpu));
  const rows = [
    ["Memory", `${size(gpu.memory_used)} of ${size(gpu.memory_total)}`],
    ["Temperature", fmt(gpu.temperature_c, " °C")],
    ["Power", fmt(gpu.power_watts, " W") + (has(gpu.power_limit_watts) ? ` of ${fmt(gpu.power_limit_watts, " W")}` : "")],
    ["Fan", has(gpu.fan_percent) ? fmt(gpu.fan_percent, "%") : fmt(gpu.fan_rpm, " rpm")],
    ["GPU clock", fmt(gpu.clock_mhz, " MHz")],
    ["Memory clock", fmt(gpu.memory_clock_mhz, " MHz")],
    ["Encode / decode", `${fmt(gpu.encoder, "%")} / ${fmt(gpu.decoder, "%")}`],
    ["PCIe", has(gpu.pcie_generation) ? `Gen ${gpu.pcie_generation} x${gpu.pcie_width ?? "?"}` : "–"],
  ];
  if (gpu.shared_memory_used) rows.push(["Shared memory", size(gpu.shared_memory_used)]);
  if (gpu.throttle_reasons.length) rows.push(["Throttled by", gpu.throttle_reasons.join(", ")]);
  card.stats.replaceChildren(...rows.map(([k, v]) => el("div", {}, el("dt", { textContent: k }), el("dd", { textContent: v }))));
}

function draw(card, points) {
  const c = card.canvas;
  const ratio = window.devicePixelRatio || 1;
  const w = c.clientWidth, h = c.clientHeight;
  c.width = w * ratio;
  c.height = h * ratio;
  const ctx = c.getContext("2d");
  ctx.scale(ratio, ratio);
  const style = getComputedStyle(document.documentElement);
  const color = (name) => style.getPropertyValue(name).trim();
  ctx.strokeStyle = color("--line");
  for (const y of [1, h / 2, h - 1]) {
    ctx.beginPath(); ctx.moveTo(0, y); ctx.lineTo(w, y); ctx.stroke();
  }
  const step = w / (HISTORY - 1);
  for (const [key, name] of [["utilization", "--amber"], ["memory", "--teal"]]) {
    ctx.strokeStyle = color(name);
    ctx.lineWidth = 2;
    ctx.beginPath();
    let pen = false;
    points.forEach((p, i) => {
      if (!has(p[key])) { pen = false; return; }
      const x = w - (points.length - 1 - i) * step;
      const y = h - 2 - (p[key] / 100) * (h - 4);
      if (pen) ctx.lineTo(x, y); else ctx.moveTo(x, y);
      pen = true;
    });
    ctx.stroke();
  }
}

function renderProcesses() {
  const needle = $("filter").value.toLowerCase();
  const rows = snapshot.gpus.flatMap((g, gpu) => g.processes.map((p) => ({ ...p, gpu })))
    .filter((p) => p.name.toLowerCase().includes(needle) || String(p.pid).includes(needle));
  rows.sort((a, b) => {
    const x = a[sort.key], y = b[sort.key];
    if (!has(x) || !has(y)) return has(x) ? -1 : has(y) ? 1 : 0;
    const order = typeof x === "string" ? x.localeCompare(y) : x - y;
    return order * sort.dir || a.pid - b.pid;
  });
  $("rows").replaceChildren(...rows.map((p) => el("tr", {},
    ...[p.gpu, p.pid, p.name, p.user ?? "–", p.kind].map((v) => el("td", { textContent: v })),
    el("td", { className: "num", textContent: size(p.memory_bytes) }),
    el("td", { className: "num", textContent: fmt(p.gpu_percent, "%") }))));
  $("empty").hidden = rows.length > 0;
  for (const th of document.querySelectorAll("th")) {
    if (th.firstElementChild.dataset.sort === sort.key) th.setAttribute("aria-sort", sort.dir > 0 ? "ascending" : "descending");
    else th.removeAttribute("aria-sort");
  }
}

function render() {
  $("machine").textContent = `${snapshot.host}, ${snapshot.os}, every ${snapshot.interval_ms} ms`;
  const notices = [
    ...snapshot.alerts.map((a) => el("p", { className: `notice ${a.severity}`, textContent: a.message })),
    ...snapshot.warnings.map((w) => el("p", { className: "notice", textContent: w })),
  ];
  if (!snapshot.gpus.length) notices.push(el("p", { className: "notice", textContent: "No GPU detected. Run “gpowl doctor” on this machine." }));
  $("notices").replaceChildren(...notices);
  const seen = new Set();
  snapshot.gpus.forEach((gpu, index) => {
    seen.add(gpu.id);
    let card = cards.get(gpu.id);
    if (!card) {
      card = createCard();
      cards.set(gpu.id, card);
      $("gpus").append(card.root);
    }
    updateCard(card, gpu, index);
    draw(card, series.get(gpu.id) || []);
  });
  for (const [id, card] of cards) {
    if (!seen.has(id)) { card.root.remove(); cards.delete(id); series.delete(id); }
  }
  $("processes").hidden = !snapshot.gpus.length;
  renderProcesses();
}

function accept(next) {
  // The stream repeats the latest sample on connect; do not plot it twice.
  for (const gpu of next.gpus) {
    const list = series.get(gpu.id) || [];
    if (!list.length || list[list.length - 1].t < next.timestamp_ms) {
      list.push({ t: next.timestamp_ms, utilization: gpu.utilization, memory: memPercent(gpu) });
      if (list.length > HISTORY) list.splice(0, list.length - HISTORY);
    }
    series.set(gpu.id, list);
  }
  snapshot = next;
  if (!document.hidden) render();
}

// fetch instead of EventSource, so the token travels in a header.
async function get(path, signal) {
  const response = await fetch(path, { signal, headers: token ? { Authorization: `Bearer ${token}` } : {} });
  if (response.status === 401) throw new Error("unauthorized");
  if (!response.ok) throw new Error(`HTTP ${response.status}`);
  return response;
}

async function connect() {
  controller?.abort();
  controller = new AbortController();
  const { signal } = controller;
  let delay = 1000;
  while (!signal.aborted) {
    try {
      const past = await (await get("api/v1/history", signal)).json();
      for (const [id, points] of Object.entries(past)) series.set(id, points.slice(-HISTORY));
      const reader = (await get("api/v1/stream", signal)).body.pipeThrough(new TextDecoderStream()).getReader();
      $("auth").hidden = true;
      $("status").textContent = "Live";
      $("status").className = "live";
      delay = 1000;
      let buffer = "";
      for (;;) {
        const { value, done } = await reader.read();
        if (done) break;
        buffer += value;
        const events = buffer.split("\n\n");
        buffer = events.pop();
        for (const event of events) {
          const data = event.split("\n").filter((l) => l.startsWith("data:")).map((l) => l.slice(5)).join("\n");
          if (data) accept(JSON.parse(data));
        }
      }
    } catch (error) {
      if (signal.aborted) return;
      if (error.message === "unauthorized") {
        $("status").textContent = "Locked";
        $("status").className = "";
        $("auth-error").textContent = token ? "That token was not accepted." : "";
        $("auth").hidden = false;
        return;
      }
      console.warn(error);
    }
    $("status").textContent = "Disconnected, retrying…";
    $("status").className = "";
    await new Promise((r) => setTimeout(r, delay));
    delay = Math.min(delay * 2, 15000);
  }
}

function applyTheme(value) {
  if (value === "auto") delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = value;
  if (snapshot) render();
}
$("theme").value = localStorage.getItem("gpowl-theme") || "auto";
$("theme").addEventListener("change", (e) => { localStorage.setItem("gpowl-theme", e.target.value); applyTheme(e.target.value); });
matchMedia("(prefers-color-scheme: dark)").addEventListener("change", () => snapshot && render());
$("filter").addEventListener("input", () => snapshot && renderProcesses());
document.querySelector("thead").addEventListener("click", (e) => {
  const key = e.target.dataset?.sort;
  if (!key) return;
  sort.dir = sort.key === key ? -sort.dir : ["name", "user", "kind", "pid", "gpu"].includes(key) ? 1 : -1;
  sort.key = key;
  if (snapshot) renderProcesses();
});
$("auth").addEventListener("submit", (e) => {
  e.preventDefault();
  token = $("token").value;
  sessionStorage.setItem("gpowl-token", token);
  connect();
});
document.addEventListener("visibilitychange", () => !document.hidden && snapshot && render());
window.addEventListener("resize", () => snapshot && render());
applyTheme($("theme").value);
connect();

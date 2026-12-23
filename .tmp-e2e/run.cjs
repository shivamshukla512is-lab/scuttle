const { spawn, execFileSync, execSync } = require("child_process"); const fs = require("fs");
const { chromium } = require("playwright-core");
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const out = []; const check = (n, ok, x = "") => { out.push(`${ok ? "PASS" : "FAIL"} ${n} ${typeof x === "string" ? x : JSON.stringify(x)}`); console.log(out.at(-1)); };
async function until(f, ms = 20000) { const t = Date.now(); while (Date.now() - t < ms) { try { const v = await f(); if (v) return v; } catch {} await sleep(50); } return null; }
const mouse = (path, hold = 0) => new Promise((r, j) => spawn("powershell", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", ".tmp-e2e/mouse.ps1", "-path", path, "-holdMs", String(hold)], { stdio: "inherit" }).on("exit", (c) => c ? j("mouse " + c) : r()));
(async () => {
  const app = spawn("src-tauri/target/release/scuttle.exe", [], { stdio: "ignore" });
  let rec;
  try {
    let b, page;
    await until(async () => { b = await chromium.connectOverCDP("http://127.0.0.1:9333"); page = b.contexts().flatMap((c) => c.pages())[0]; return page; }, 60000);
    check("app starts", !!page);
    page.on("pageerror", (e) => check("no page errors", false, e.message));
    await sleep(2500);
    const inv = (c, a) => page.evaluate(([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a), [c, a]);
    await page.evaluate(() => { window.log = []; const T = window.__TAURI_INTERNALS__; for (const event of ["walk", "layout"]) T.invoke("plugin:event|listen", { event, target: { kind: "Any" }, handler: T.transformCallback((e) => window.log.push([Math.round(performance.now()), event, event === "walk" ? e.payload.mode : e.payload.expanded, e.payload.facingLeft])) }); });
    const screen = await page.evaluate(() => [window.screen.width, window.screen.height, screen.availHeight, devicePixelRatio]);
    check("screen", true, screen);
    const [W, , H] = screen;
    const pos = async () => (await inv("get_settings")).crabPos;
    const take = () => page.evaluate(() => window.log.splice(0));
    const modes = (l) => l.filter((e) => e[1] === "walk").map((e) => e[2] + (e[2] === "hit" ? (e[3] ? "L" : "R") : "")).join(" ");
    // Where the crab is now: window position plus the layout's offset.
    const at = async () => { const l = await inv("get_layout"); const [x, y] = await page.evaluate(async () => { const p = await window.__TAURI_INTERNALS__.invoke("plugin:window|outer_position", { label: "main" }).catch(() => null); return p ? [p.x, p.y] : [screenX, screenY]; }); return [Math.round(x + l.crabX + 32), Math.round(y + l.crabY + 45)]; };
    rec = spawn("ffmpeg", ["-y", "-v", "error", "-f", "gdigrab", "-framerate", "60", "-draw_mouse", "1", "-i", "desktop", "-c:v", "libx264", "-preset", "ultrafast", "-qp", "0", `rec.mkv`], { stdio: ["pipe", "inherit", "inherit"] });
    await sleep(1500); const t0 = Date.now();

    let a = await at(); check("found him", true, a);
    await take();
    await mouse(`${a};${W * 0.6 | 0},${H * 0.5 | 0},900`.replace(";", ",0;"), 250); await sleep(1200);
    let l = await take(); let p = await pos();
    check("gentle drop stays put, mid-screen", modes(l) === "carried still" && Math.abs(p[1] + 45 - H * 0.5) < 6, [modes(l), p]);


    const { execFile } = require("child_process");
    const V = process.env.V;
    const look = (path, name) => new Promise((r) => execFile("powershell", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", ".tmp-e2e/mouse.ps1", "-path", path, "-holdMs", "400", "-look", `.tmp-e2e/${V}-${name}.png`], (e, o) => r(+(/SHELL (\d+)/.exec(o + e)?.[1] ?? -1))));
    // The build pretends the desktop is two monitors, split down the middle.
    for (const [name, x, y] of [["same", 850, 300], ["other", 200, 300], ["back", 650, 400], ["other2", 420, 500]]) {
      a = await at();
      const n = await look(`${a},0;${x},${y},700`, name); await sleep(900);
      const m2 = modes(await take());
      check(`visible while held: ${name}`, n > 100, [n, m2]);
      const b2 = await at(); check(`put down there: ${name}`, Math.abs(b2[0] - x) < 26 && Math.abs(b2[1] - y) < 26, [b2, x, y]);
    }
    for (const [name, path] of [
      ["down into the corner", "420,300,500;150,480,120"], ["up into the corner", "420,420,500;150,250,120"], ["down right", "100,250,500;370,430,120"], ["hard left", "430,350,500;170,300,110"]]) {
      a = await at();
      await mouse(`${a},0;${path}`); await sleep(4800);
      const l2 = modes(await take()); const p2 = await pos(), q2 = await at();
      check(name, /^carried thrown hit[LR]( fall)?.*still$/.test(l2) && l2.match(/hit/g).length === 1 && Math.abs(q2[0] - 32 - p2[0]) <= 1, [l2, p2, q2]);
    }
    a = await at(); const fly = mouse(`${a},0;430,350,500;170,300,110`);
    await until(async () => /thrown/.test(modes(await page.evaluate(() => window.log))));
    await inv("plugin:event|emit", { event: "open-card", payload: false });
    const early = await page.locator(".card").isVisible(); await fly; const late = await until(() => page.locator(".card").isVisible(), 6000);
    check("card waits for the landing", !early && late, [early, !!late]);
  } catch (e) { check("script finished", false, String(e).slice(0, 500)); }
  if (rec) { rec.stdin.write("q"); await new Promise((r) => rec.on("exit", r)); }
  try { execSync(`taskkill /F /T /PID ${app.pid}`); } catch {}
  fs.writeFileSync(`.tmp-e2e/result-${process.env.V}.txt`, out.join("\n") + "\n");
})();

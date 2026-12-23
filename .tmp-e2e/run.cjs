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
    rec = spawn("ffmpeg", ["-y", "-v", "error", "-f", "gdigrab", "-framerate", "30", "-draw_mouse", "1", "-i", "desktop", "-c:v", "libx264", "-preset", "ultrafast", "-qp", "0", "rec.mkv"], { stdio: ["pipe", "inherit", "inherit"] });
    await sleep(1500); const t0 = Date.now();

    let a = await at(); check("found him", true, a);
    await take();
    await mouse(`${a};${W * 0.6 | 0},${H * 0.5 | 0},900`.replace(";", ",0;"), 250); await sleep(1200);
    let l = await take(); let p = await pos();
    check("gentle drop stays put, mid-screen", modes(l) === "carried still" && Math.abs(p[1] + 45 - H * 0.5) < 6, [modes(l), p]);

    a = await at();
    // Up and back to the right, then a fast swing left, letting go on the move.
    await mouse(`${a},0;${W - 120},${H * 0.45 | 0},500;${W - 420},${H * 0.36 | 0},150`); await sleep(5500);
    l = await take(); p = await pos();
    check("hard throw left", /^carried thrown hitL fall .*dazed still$/.test(modes(l)), modes(l));
    check("on the taskbar", p[1] === H - 64, p);
    let q = await at(); check("he is where the save says", Math.abs(q[0] - 32 - p[0]) <= 1 && Math.abs(q[1] - 45 - p[1]) <= 1, [q, p]);

    a = await at();
    await mouse(`${a},0;150,${H * 0.6 | 0},500;450,${H * 0.5 | 0},150`); await sleep(5500);
    l = await take(); check("hard throw right", /^carried thrown hitR fall .*dazed still$/.test(modes(l)), modes(l));

    a = await at();
    await mouse(`${a},0;${W * 0.5 | 0},${H * 0.6 | 0},500;${(W * 0.5 | 0) + 10},${(H * 0.6 | 0) - 110},100`); await sleep(3000);
    l = await take(); check("a toss just lands", /^carried thrown fall/.test(modes(l)) && !/hit|dazed/.test(modes(l)), modes(l));

    a = await at();
    const flying = mouse(`${a},0;${W - 120},${H * 0.45 | 0},500;${W - 420},${H * 0.36 | 0},150`);
    await until(async () => /thrown/.test(modes(await page.evaluate(() => window.log))));
    await inv("plugin:event|emit", { event: "open-card", payload: true });
    await sleep(250); const during = await page.locator(".card").isVisible(); const m = modes(await page.evaluate(() => window.log));
    await flying; const after = await until(() => page.locator(".card").isVisible(), 6000);
    l = await take(); check("card waits for the landing", !during && after, [during, !!after, m, modes(l)]);
    await sleep(500); fs.writeFileSync(".tmp-e2e/card.png", await page.screenshot());
    const sw = page.getByRole("switch", { name: "Let him fly when you throw him" });
    check("switch is on", await sw.isChecked()); await sw.click(); await sleep(300);
    check("switch saved", (await inv("get_settings")).throwing === false);
    await page.keyboard.press("Escape"); await sleep(400); await take();
    a = await at();
    await mouse(`${a},0;${W - 120},${H * 0.45 | 0},500;${W - 420},${H * 0.36 | 0},150`); await sleep(1500);
    l = await take(); check("switched off, he stays where he's let go", modes(l) === "carried still", modes(l));
  } catch (e) { check("script finished", false, String(e).slice(0, 500)); }
  if (rec) { rec.stdin.write("q"); await new Promise((r) => rec.on("exit", r)); }
  try { execSync(`taskkill /F /T /PID ${app.pid}`); } catch {}
  fs.writeFileSync(".tmp-e2e/result.txt", out.join("\n") + "\n");
})();

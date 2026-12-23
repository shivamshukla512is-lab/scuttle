const { spawn, execSync } = require("child_process");
const { chromium } = require("playwright-core");
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const out = []; let bad = 0, lastErr = "";
const check = (name, ok, extra = "") => { out.push(`${ok ? "PASS" : "FAIL"} ${name} ${extra}`); if (!ok) bad++; };
const post = async (path, body) => (await fetch("http://127.0.0.1:47821/scuttle/" + path, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) })).text();
const ev = (session_id, hook_event_name, more = {}) => post("hook", { session_id, hook_event_name, cwd: "C:\\work\\" + session_id, ...more });
const perm = (sid, agent_id, command) => ev(sid, "PermissionRequest", { agent_id, tool_name: "Bash", tool_input: { command } });
async function until(f, ms = 8000) { const t = Date.now(); while (Date.now() - t < ms) { try { if (await f()) return true; } catch (e) { lastErr = String(e).slice(0, 500); } await sleep(50); } return false; }
(async () => {
  const app = spawn("src-tauri/target/release/scuttle.exe", [], { env: { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: "--remote-debugging-port=9333" }, stdio: "ignore" });
  let exit = "running"; app.on("exit", (c, sig) => (exit = `exited ${c} ${sig}`)); app.on("error", (e) => (exit = String(e)));
  try {
    let b; check("app starts", await until(async () => (b = await chromium.connectOverCDP("http://127.0.0.1:9333")), 40000), exit + " | " + lastErr);
    if (!b) {
      let info = ""; for (const c of ["dir /b src-tauri\\target\\release\\*.exe", "netstat -ano | findstr \"9333 47821\"", "tasklist | findstr /i \"scuttle webview\"", "wmic process where \"name='msedgewebview2.exe'\" get commandline"]) { try { info += execSync(c).toString().slice(0, 700) + " ## "; } catch (e) { info += "none ## "; } }
      check("diagnostics", false, info.replace(/\r?\n/g, " / "));
    }
    let page; const found = await until(async () => { if ((page = b.contexts().flatMap((c) => c.pages())[0])) return true; await b.close(); b = await chromium.connectOverCDP("http://127.0.0.1:9333"); return (page = b.contexts().flatMap((c) => c.pages())[0]); }, 20000);
    if (!found) { check("page found", false, JSON.stringify(await (await fetch("http://127.0.0.1:9333/json")).json()).slice(0, 800) + lastErr); throw "no page"; }
    page.on("pageerror", (e) => check("no page errors", false, e.message));
    await sleep(3000);
    await page.evaluate(() => window.__TAURI_INTERNALS__.invoke("connect_claude"));
    await ev("alpha", "UserPromptSubmit"); await ev("alpha", "PreToolUse", { tool_name: "Edit", tool_input: { file_path: "C:\\work\\alpha\\main.py" } });
    await ev("beta", "UserPromptSubmit"); await ev("beta", "Stop", { last_assistant_message: "## All **done** here\n\nMore." });
    const long = "echo start\n" + "x".repeat(3000) + "\necho LAST_PART";
    const r1 = perm("alpha", "a1", long);
    await sleep(300);
    const r2 = perm("alpha", "a2", "git push");
    check("card opens by itself", await until(() => page.locator(".card").isVisible()));
    const rows = await page.locator(".sessions button").allInnerTexts();
    check("both sessions listed", rows.length === 2 && /alpha/.test(rows[0]) && /beta/.test(rows[1]) && /All done here/.test(rows[1]), JSON.stringify(rows));
    check("counts requests", await until(async () => /1 of 2/.test(await page.locator(".ask-title").innerText())), await page.locator(".ask-title").innerText());
    const cmd = page.locator(".cmd");
    check("whole command there", (await cmd.innerText()).trim() === long);
    check("command can be scrolled to its end", await cmd.evaluate((e) => { e.scrollTop = 1e6; return e.scrollHeight > e.clientHeight && e.scrollTop + e.clientHeight >= e.scrollHeight - 1; }));
    const h = await page.locator(".card").evaluate((e) => [e.getBoundingClientRect().top, e.getBoundingClientRect().bottom, innerHeight]);
    check("card inside window", h[0] >= 0 && h[1] <= h[2], JSON.stringify(h));
    await page.getByRole("button", { name: "Allow", exact: true }).click();
    check("first gets Allow", /"allow"/.test(await r1));
    check("second takes its place", await until(async () => (await cmd.innerText()).trim() === "git push"));
    check("buttons pause for the new one", await page.getByRole("button", { name: "Deny", exact: true }).isDisabled());
    await page.getByRole("button", { name: "Deny", exact: true }).click();
    check("second gets Deny", /"deny"/.test(await r2));
    await sleep(1500);
    check("card closes after the last answer", !(await page.locator(".card").isVisible()));
    // Look at beta while alpha is busier
    if (!(await page.locator(".card").isVisible())) { await page.evaluate(() => window.__TAURI_INTERNALS__.invoke("plugin:event|emit", { event: "toggle-card", payload: null })); await until(() => page.locator(".card").isVisible()); }
    await page.locator(".sessions button").nth(1).click();
    await ev("alpha", "PreToolUse", { tool_name: "Bash", tool_input: { command: "npm test" } }); await sleep(400);
    check("card stays on the chosen session", /beta/.test(await page.locator("h1").innerText()), await page.locator("h1").innerText());
    check("list updates live", /Running npm test/.test(await page.locator(".sessions button").first().innerText()));
    await page.locator(".sessions button").nth(0).click();
    await page.locator(".next input").fill("write the docs"); await page.keyboard.press("Enter");
    await until(async () => /write the docs/.test(await page.locator(".next ol").innerText()));
    check("up next still works", /write the docs/.test(await ev("alpha", "Stop")));
  } catch (e) { check("script finished", false, String(e).slice(0, 600)); }
  try { execSync(`taskkill /F /T /PID ${app.pid}`); } catch {}
  console.log(out.join("\n"));
  console.log(`::notice title=e2e::${out.join(" @@ ").replace(/[\r\n%]+/g, " / ").replace(/x{50,}/g, "xxx")}`);
  process.exit(bad ? 1 : 0);
})();

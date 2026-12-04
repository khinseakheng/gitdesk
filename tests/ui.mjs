import assert from "node:assert/strict";
import { writeFile, mkdir } from "node:fs/promises";
import { browser, inlineBuild } from "../scripts/browser.mjs";
const app = await browser();
try {
  const url = await inlineBuild();
  async function evaluate(expression) {
    let response;
    try {
      response = await app.command("Runtime.evaluate", {
        expression,
        returnByValue: true,
        awaitPromise: true,
      });
    } catch (cause) {
      throw new Error(`UI evaluation failed: ${expression}`, { cause });
    }
    if (response.exceptionDetails)
      throw new Error(response.exceptionDetails.text);
    return response.result.value;
  }
  async function until(expression) {
    for (let n = 0; n < 100; n++) {
      // Conditions can return DOM nodes; serialize only their truth value.
      if (await evaluate(`Boolean(${expression})`)) return;
      await new Promise((r) => setTimeout(r, 50));
    }
    throw new Error(`UI condition failed: ${expression}`);
  }
  async function click(label) {
    await evaluate(
      `document.querySelector('[aria-label=${JSON.stringify(label)}]').click()`,
    );
  }
  async function fill(selector, value) {
    await evaluate(
      `document.querySelector(${JSON.stringify(selector)}).focus();document.querySelector(${JSON.stringify(selector)}).select();`,
    );
    await app.command("Input.insertText", { text: value });
  }
  async function changeSelect(id, value) {
    await evaluate(
      `(()=>{const field=document.getElementById(${JSON.stringify(id)});field.value=${JSON.stringify(value)};field.dispatchEvent(new Event('change',{bubbles:true}));})()`,
    );
  }
  async function size(width, height) {
    await app.command("Emulation.setDeviceMetricsOverride", {
      width,
      height,
      deviceScaleFactor: 1,
      mobile: false,
    });
  }
  async function screenshot(name) {
    const { data } = await app.command("Page.captureScreenshot", {
      format: "png",
    });
    await mkdir("docs/screenshots/preferences", { recursive: true });
    await writeFile(
      `docs/screenshots/${name}.png`,
      Buffer.from(data, "base64"),
    );
  }
  await size(1440, 900);
  await app.command("Page.navigate", { url });
  await until(
    "document.querySelector('h1')?.textContent.includes('next move')",
  );
  assert.equal(
    await evaluate("document.querySelectorAll('.recent-row').length"),
    0,
  );
  assert.equal(
    await evaluate(
      "document.querySelectorAll('.tool-group button:disabled').length",
    ),
    6,
  );
  await screenshot("A04-welcome-dark-1440");
  await evaluate(
    "[...document.querySelectorAll('button')].find(b=>b.textContent.includes('Open a repository')).click()",
  );
  assert.equal(
    await evaluate(
      "[...document.querySelectorAll('dialog button')].find(b=>b.textContent.includes('Browse'))?.disabled",
    ),
    true,
  );
  assert.match(
    await evaluate("document.getElementById('browse-help')?.textContent"),
    /desktop app/,
  );
  await fill("dialog input", "/tmp/repo");
  await evaluate("document.querySelector('form').requestSubmit()");
  await until(
    "document.querySelector('[role=alert]')?.textContent.includes('desktop app')",
  );
  await screenshot("B01-open-native-required");
  await click("Close dialog");
  await click("Preferences");
  await until(
    "document.getElementById('setting-appearance.mode') && !document.getElementById('setting-appearance.mode').disabled",
  );
  for (const [width, height] of [
    [1440, 900],
    [1024, 700],
  ]) {
    await size(width, height);
    for (const [id, name] of [
      ["light", "Light"],
      ["dark", "Dark"],
      ["midnight", "Midnight"],
      ["fjord", "Fjord"],
      ["violet", "Violet"],
      ["highContrast", "High Contrast"],
    ]) {
      await click(`Use ${name} palette`);
      await until(
        `document.documentElement.dataset.palette===${JSON.stringify(id)}`,
      );
      const fits = await evaluate(
        `(()=>{const r=document.querySelector('.preferences-dialog').getBoundingClientRect();return r.left>=0&&r.right<=${width}+1&&r.top>=0&&r.bottom<=${height}+1;})()`,
      );
      assert.ok(fits, `${id} preferences must fit ${width}x${height}`);
      await screenshot(`preferences/${id}-${width}`);
    }
  }
  await changeSelect("setting-appearance.darkPalette", "midnight");
  await changeSelect("setting-appearance.mode", "system");
  await app.command("Emulation.setEmulatedMedia", {
    features: [{ name: "prefers-color-scheme", value: "dark" }],
  });
  await until("document.documentElement.dataset.palette==='midnight'");
  await app.command("Emulation.setEmulatedMedia", {
    features: [{ name: "prefers-color-scheme", value: "light" }],
  });
  await until("document.documentElement.dataset.palette==='light'");
  await changeSelect("setting-appearance.mode", "dark");
  await until("document.documentElement.dataset.palette==='midnight'");
  await fill('[aria-label="Search preferences"]', "fetch");
  await until(
    "document.querySelector('.preferences-content h3')?.textContent==='General'",
  );
  assert.match(
    await evaluate("document.querySelector('.dependency-note').textContent"),
    /Auto-fetch/,
  );
  await fill('[aria-label="Search preferences"]', "");
  await fill('[id="setting-git.defaultInitBranch"]', "release/default");
  await click("Close preferences");
  await until(
    "document.querySelector('[role=alertdialog]')?.textContent.includes('unsaved')",
  );
  await evaluate(
    "[...document.querySelectorAll('.preferences-confirm button')].find(b=>b.textContent.includes('Keep editing')).click()",
  );
  await evaluate(
    "[...document.querySelectorAll('.branch-setting button')].find(b=>b.textContent==='Apply').click()",
  );
  await until(
    "document.querySelector('.branch-setting button.primary-button').disabled && !document.getElementById('setting-git.defaultInitBranch').disabled",
  );
  await click("Close preferences");
  await evaluate(
    "[...document.querySelectorAll('button')].find(b=>b.textContent.includes('Start something new')).click()",
  );
  assert.equal(
    await evaluate("document.querySelectorAll('dialog input')[1].value"),
    "release/default",
  );
  await click("Close dialog");
  await app.command("Page.reload");
  await until("document.querySelector('h1')");
  await until("document.documentElement.dataset.palette==='midnight'");
  await app.command("Input.dispatchKeyEvent", {
    type: "keyDown",
    key: "p",
    code: "KeyP",
    modifiers: 2,
  });
  await app.command("Input.dispatchKeyEvent", {
    type: "keyUp",
    key: "p",
    code: "KeyP",
    modifiers: 2,
  });
  await until(
    "document.querySelector('[aria-label=\"Command palette\"]')?.open",
  );
  await fill('[aria-label="Search commands"]', "preferences");
  await evaluate("document.querySelector('.command-results button').click()");
  await until("document.querySelector('.preferences-dialog')?.open");
  await evaluate(
    "[...document.querySelectorAll('.preferences-nav nav button')].find(b=>b.textContent==='Accessibility').click()",
  );
  await changeSelect("setting-appearance.scale", "150");
  await until(
    "document.documentElement.style.getPropertyValue('--ui-scale')==='1.5'",
  );
  assert.ok(
    await evaluate(
      `(()=>{const dialog=document.querySelector('.preferences-dialog').getBoundingClientRect();return dialog.left>=0&&dialog.right<=1025&&dialog.top>=0&&dialog.bottom<=701;})()`,
    ),
    "150% preferences must remain inside the minimum viewport",
  );
  await screenshot("preferences/accessibility-150-percent-1024");
  for (const scale of [80, 100, 125, 150]) {
    await changeSelect("setting-appearance.scale", String(scale));
    await until(
      `document.documentElement.style.getPropertyValue('--ui-scale')===${JSON.stringify(String(scale / 100))}`,
    );
    for (const [width, height] of [
      [1024, 700],
      [1920, 1080],
      [1440, 900],
    ]) {
      await size(width, height);
      await until(
        `(()=>{const shell=document.querySelector('.app').getBoundingClientRect();const status=document.querySelector('.statusbar').getBoundingClientRect();return Math.abs(shell.top)<2&&Math.abs(shell.left)<2&&Math.abs(shell.right-${width})<2&&Math.abs(shell.bottom-${height})<2&&Math.abs(status.bottom-${height})<2;})()`,
      );
    }
  }
  await changeSelect("setting-appearance.scale", "100");
  await click("Close preferences");
  console.log(
    "PASS: compiled UI with no Git mocks; native guard, six-palette screenshot matrix, live OS appearance, explicit override, search, unsaved draft, init-branch consumer, restart and command palette.",
  );
} finally {
  app.close();
}

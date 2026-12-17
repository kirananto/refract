// Runs the extension against a stand-in for the VS Code API and a real refract binary:
//
//   cargo build && node editors/vscode/test.js target/debug/refract
//
// It checks what the extension does with the API; it does not start VS Code.
const assert = require("assert");
const { execFileSync } = require("child_process");
const fs = require("fs");
const Module = require("module");
const os = require("os");
const path = require("path");

const refract = path.resolve(process.argv[2] || "target/debug/refract");
assert(fs.existsSync(refract), `no refract binary at ${refract}`);

// A repository with one commit and one uncommitted change.
const repo = fs.mkdtempSync(path.join(os.tmpdir(), "refract-vscode-"));
const git = (...args) => execFileSync("git", args, { cwd: repo, env: { ...process.env, GIT_CONFIG_GLOBAL: os.devNull, GIT_CONFIG_NOSYSTEM: "1" } });
git("init", "-q", "-b", "main");
git("config", "user.email", "test@example.com");
git("config", "user.name", "refract test");
fs.writeFileSync(path.join(repo, "price.ts"), "export function total(cents: number) {\n  return cents;\n}\n");
fs.writeFileSync(path.join(repo, "cart.ts"), "import { total } from './price';\nexport const sum = total(1);\n");
git("add", "-A");
git("commit", "-q", "-m", "base");
fs.writeFileSync(path.join(repo, "price.ts"), "export function total(cents: number, currency: string) {\n  return cents;\n}\n");

// The stand-in API: only what the extension uses.
const settings = { path: refract, base: "HEAD" };
const state = { commands: {}, panels: [], errors: [], onSave: null };
const vscode = {
  ViewColumn: { Beside: -2 },
  commands: { registerCommand: (name, run) => ((state.commands[name] = run), { dispose() {} }) },
  window: {
    activeTextEditor: undefined,
    showErrorMessage: (message) => state.errors.push(message),
    createWebviewPanel: (type, title, column, options) => {
      const panel = { type, title, column, options, webview: { html: "" }, revealed: 0, reveal: () => panel.revealed++, onDidDispose: (run) => (panel.dispose = run) };
      state.panels.push(panel);
      return panel;
    },
  },
  workspace: {
    workspaceFolders: undefined,
    getWorkspaceFolder: () => undefined,
    getConfiguration: (section) => (assert.strictEqual(section, "refract"), { get: (key) => settings[key] }),
    onDidSaveTextDocument: (run) => ((state.onSave = run), { dispose() {} }),
  },
};
const load = Module._load;
Module._load = (request, ...rest) => (request === "vscode" ? vscode : load(request, ...rest));

const manifest = require("./package.json");
const extension = require(path.resolve(__dirname, manifest.main));
const wait = (ms) => new Promise((done) => setTimeout(done, ms));

(async () => {
  const context = { subscriptions: [] };
  extension.activate(context);
  assert.strictEqual(context.subscriptions.length, 2);
  // Every command the manifest contributes is registered.
  const show = state.commands[manifest.contributes.commands[0].command];
  assert(show, "the contributed command is registered");
  for (const key of Object.keys(manifest.contributes.configuration.properties)) {
    assert(key.replace("refract.", "") in settings, `${key} is read`);
  }

  // No folder open: an error, no panel.
  await show();
  assert.strictEqual(state.panels.length, 0);
  assert.match(state.errors[0], /open a folder/);

  // A folder: the map is drawn in a webview that runs no scripts.
  vscode.workspace.workspaceFolders = [{ uri: { fsPath: repo } }];
  await show();
  const panel = state.panels[0];
  assert.deepStrictEqual(panel.options, { enableScripts: false });
  assert.match(panel.webview.html, /Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'"/);
  assert.match(panel.webview.html, /<svg[\s\S]*price\.ts[\s\S]*cart\.ts[\s\S]*<\/svg>/, "the changed file and its dependent are on the map");
  assert(!/<script/i.test(panel.webview.html), "no script in the page");

  // Running the command again reuses the panel.
  await show();
  assert.strictEqual(state.panels.length, 1);
  assert.strictEqual(panel.revealed, 1);

  // A save redraws it. The new file uses the changed one: a file with no link is not drawn.
  fs.writeFileSync(path.join(repo, "extra.ts"), "import { total } from './price';\nexport const extra = total(1, 'EUR');\n");
  state.onSave();
  await wait(1500);
  assert.match(panel.webview.html, /extra\.ts/, "the new file appears after a save");

  // A missing binary and a refract error are shown, escaped, instead of the map.
  settings.path = path.join(repo, "no-such-refract");
  await show();
  assert.match(panel.webview.html, /was not found\. Install refract/);
  settings.path = refract;
  settings.base = "<no-such-ref>";
  await show();
  assert.match(panel.webview.html, /could not draw the impact map/);
  assert(panel.webview.html.includes("&lt;no-such-ref&gt;") && !panel.webview.html.includes("<no-such-ref>"), "error text is escaped");

  // Once closed, a save does nothing.
  panel.dispose();
  const before = panel.webview.html;
  state.onSave();
  await wait(600);
  assert.strictEqual(panel.webview.html, before);

  fs.rmSync(repo, { recursive: true, force: true });
  console.log("ok: the extension draws, redraws and reports errors");
})().catch((error) => {
  console.error(error);
  process.exit(1);
});

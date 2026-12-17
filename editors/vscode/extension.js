// refract impact map for VS Code: runs `refract --format svg` in the workspace and shows the
// result beside the editor, redrawing when a file is saved. No dependencies, no build step.
const vscode = require("vscode");
const { execFile } = require("child_process");

const escapeHtml = (text) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

// The webview runs no scripts and loads nothing: the SVG is inlined and animates with CSS.
const page = (body) => `<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'">
<style>
  body { margin: 0; padding: 16px; }
  svg { max-width: 100%; height: auto; display: block; margin: 0 auto; }
  pre { white-space: pre-wrap; font-family: var(--vscode-editor-font-family, monospace); }
</style>
</head>
<body>${body}</body>
</html>`;

const failure = (message) =>
  page(`<p>refract could not draw the impact map.</p><pre>${escapeHtml(message)}</pre>`);

// `refract --format svg`, compared against the configured base when there is one.
function command(config) {
  const base = (config.get("base") || "").trim();
  return { bin: config.get("path") || "refract", args: ["--format", "svg", ...(base ? ["--base", base] : [])] };
}

function draw(folder) {
  const { bin, args } = command(vscode.workspace.getConfiguration("refract"));
  return new Promise((resolve) => {
    execFile(bin, args, { cwd: folder, maxBuffer: 32 * 1024 * 1024 }, (error, stdout, stderr) => {
      if (error) {
        const missing = error.code === "ENOENT";
        resolve(failure(missing ? `\`${bin}\` was not found. Install refract, or set "refract.path".` : stderr || error.message));
      } else {
        resolve(page(stdout));
      }
    });
  });
}

function activate(context) {
  let panel;
  let folder;
  let pending;

  const refresh = async () => {
    const html = await draw(folder);
    if (panel) panel.webview.html = html;
  };

  const show = vscode.commands.registerCommand("refract.showImpactMap", async () => {
    const editor = vscode.window.activeTextEditor;
    const workspace = (editor && vscode.workspace.getWorkspaceFolder(editor.document.uri)) || (vscode.workspace.workspaceFolders || [])[0];
    if (!workspace) {
      vscode.window.showErrorMessage("refract: open a folder inside a git repository first.");
      return;
    }
    folder = workspace.uri.fsPath;
    if (panel) {
      panel.reveal(vscode.ViewColumn.Beside);
    } else {
      panel = vscode.window.createWebviewPanel("refract.impactMap", "refract: impact map", vscode.ViewColumn.Beside, { enableScripts: false });
      panel.onDidDispose(() => {
        panel = undefined;
        clearTimeout(pending);
      });
    }
    await refresh();
  });

  // Redraw shortly after a save, while the map is open.
  const onSave = vscode.workspace.onDidSaveTextDocument(() => {
    if (!panel) return;
    clearTimeout(pending);
    pending = setTimeout(refresh, 300);
  });

  context.subscriptions.push(show, onSave);
}

function deactivate() {}

module.exports = { activate, deactivate };

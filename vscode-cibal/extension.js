const vscode = require('vscode');
const path = require('path');
const fs = require('fs');
const { execFile, spawn } = require('child_process');

let runTerminal = null;
let diagCollection = null;
let lspClient = null;

function findCompilerRoot(filePath) {
  if (filePath) {
    let dir = path.dirname(filePath);
    for (let i = 0; i < 8; i++) {
      const candidate = path.join(dir, 'transpiler', 'Cargo.toml');
      if (fs.existsSync(candidate)) {
        return path.join(dir, 'transpiler');
      }
      const parent = path.dirname(dir);
      if (parent === dir) break;
      dir = parent;
    }
  }
  const folders = vscode.workspace.workspaceFolders || [];
  for (const f of folders) {
    const candidate = path.join(f.uri.fsPath, 'transpiler', 'Cargo.toml');
    if (fs.existsSync(candidate)) {
      return path.join(f.uri.fsPath, 'transpiler');
    }
  }
  return null;
}

function resolveCibalCommand(filePath) {
  const config = vscode.workspace.getConfiguration('cibal');
  const configuredBin = (config.get('transpilerPath') || '').trim();
  if (configuredBin) {
    return { bin: configuredBin, prefixArgs: [] };
  }
  const root = findCompilerRoot(filePath);
  if (root) {
    const exe = process.platform === 'win32' ? 'cibal.exe' : 'cibal';
    const projectBin = path.join(path.dirname(root), 'bin', exe);
    const releaseBin = path.join(root, 'target', 'release', exe);
    const debugBin = path.join(root, 'target', 'debug', exe);
    if (fs.existsSync(projectBin)) {
      return { bin: projectBin, prefixArgs: [] };
    }
    if (fs.existsSync(releaseBin)) {
      return { bin: releaseBin, prefixArgs: [] };
    }
    if (fs.existsSync(debugBin)) {
      return { bin: debugBin, prefixArgs: [] };
    }
    return {
      bin: 'cargo',
      prefixArgs: ['run', '--quiet', '--manifest-path', path.join(root, 'Cargo.toml'), '--']
    };
  }
  return { bin: 'cibal', prefixArgs: [] };
}

// ── Minimal zero-dependency stdio JSON-RPC 2.0 LSP client ───────────────────

class CibalLspClient {
  constructor(bin, args) {
    this.bin = bin;
    this.args = args;
    this.proc = null;
    this.nextId = 1;
    this.pending = new Map();
    this.buffer = Buffer.alloc(0);
    this.ready = false;
    this.disposed = false;
    this.docVersions = new Map();
  }

  start() {
    if (this.proc || this.disposed) return;
    try {
      this.proc = spawn(this.bin, this.args, { stdio: ['pipe', 'pipe', 'pipe'] });
    } catch (_err) {
      this.proc = null;
      return;
    }

    this.proc.stdout.on('data', (chunk) => this._onData(chunk));
    this.proc.on('error', () => {
      this.ready = false;
      this.proc = null;
      this._rejectAll(new Error('cibal lsp failed to start'));
    });
    this.proc.on('exit', () => {
      this.ready = false;
      this.proc = null;
      this._rejectAll(new Error('cibal lsp exited'));
    });

    const rootUri =
      vscode.workspace.workspaceFolders && vscode.workspace.workspaceFolders.length > 0
        ? vscode.workspace.workspaceFolders[0].uri.toString()
        : null;

    this.sendRequest('initialize', {
      processId: process.pid,
      rootUri,
      capabilities: {}
    })
      .then(() => {
        this.ready = true;
        this.sendNotification('initialized', {});
        // Sync any already-open .cib documents
        for (const doc of vscode.workspace.textDocuments) {
          if (isCibalDoc(doc)) {
            this.didOpen(doc);
          }
        }
      })
      .catch(() => {
        this.ready = false;
      });
  }

  _rejectAll(err) {
    for (const [, p] of this.pending) {
      clearTimeout(p.timer);
      p.reject(err);
    }
    this.pending.clear();
  }

  _sendRaw(obj) {
    if (!this.proc || !this.proc.stdin || this.proc.stdin.destroyed) return false;
    const body = Buffer.from(JSON.stringify(obj), 'utf8');
    const header = Buffer.from(`Content-Length: ${body.length}\r\n\r\n`, 'ascii');
    try {
      this.proc.stdin.write(Buffer.concat([header, body]));
      return true;
    } catch (_err) {
      return false;
    }
  }

  sendRequest(method, params) {
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.pending.delete(id);
        reject(new Error(`LSP timeout: ${method}`));
      }, 5000);
      this.pending.set(id, { resolve, reject, timer });
      if (!this._sendRaw({ jsonrpc: '2.0', id, method, params })) {
        clearTimeout(timer);
        this.pending.delete(id);
        reject(new Error(`LSP write failed: ${method}`));
      }
    });
  }

  sendNotification(method, params) {
    this._sendRaw({ jsonrpc: '2.0', method, params });
  }

  _onData(chunk) {
    this.buffer = Buffer.concat([this.buffer, chunk]);
    while (true) {
      const headerEnd = this.buffer.indexOf('\r\n\r\n');
      if (headerEnd === -1) break;
      const headerStr = this.buffer.slice(0, headerEnd).toString('ascii');
      const m = /Content-Length:\s*(\d+)/i.exec(headerStr);
      if (!m) {
        this.buffer = this.buffer.slice(headerEnd + 4);
        continue;
      }
      const length = parseInt(m[1], 10);
      const total = headerEnd + 4 + length;
      if (this.buffer.length < total) break;
      const bodyStr = this.buffer.slice(headerEnd + 4, total).toString('utf8');
      this.buffer = this.buffer.slice(total);
      let msg;
      try {
        msg = JSON.parse(bodyStr);
      } catch (_err) {
        continue;
      }
      this._handleMessage(msg);
    }
  }

  _handleMessage(msg) {
    if (msg.id !== undefined && this.pending.has(msg.id)) {
      const p = this.pending.get(msg.id);
      this.pending.delete(msg.id);
      clearTimeout(p.timer);
      if (msg.error) {
        p.reject(new Error(msg.error.message || 'LSP error'));
      } else {
        p.resolve(msg.result);
      }
      return;
    }
    if (msg.method === 'textDocument/publishDiagnostics' && msg.params && diagCollection) {
      const uri = vscode.Uri.parse(msg.params.uri);
      const diags = (msg.params.diagnostics || []).map((d) => {
        const start = new vscode.Position(d.range.start.line, d.range.start.character);
        const end = new vscode.Position(d.range.end.line, d.range.end.character);
        const sev =
          d.severity === 2
            ? vscode.DiagnosticSeverity.Warning
            : vscode.DiagnosticSeverity.Error;
        const vd = new vscode.Diagnostic(new vscode.Range(start, end), d.message, sev);
        vd.code = d.code;
        vd.source = d.source || 'cibal';
        return vd;
      });
      diagCollection.set(uri, diags);
    }
  }

  didOpen(doc) {
    if (!this.ready || !isCibalDoc(doc)) return;
    const uri = doc.uri.toString();
    const version = doc.version || 1;
    this.docVersions.set(uri, version);
    this.sendNotification('textDocument/didOpen', {
      textDocument: {
        uri,
        languageId: 'cibal',
        version,
        text: doc.getText()
      }
    });
  }

  didChange(doc) {
    if (!this.ready || !isCibalDoc(doc)) return;
    const uri = doc.uri.toString();
    if (!this.docVersions.has(uri)) {
      this.didOpen(doc);
      return;
    }
    const version = doc.version || (this.docVersions.get(uri) + 1);
    this.docVersions.set(uri, version);
    this.sendNotification('textDocument/didChange', {
      textDocument: { uri, version },
      contentChanges: [{ text: doc.getText() }]
    });
  }

  didSave(doc) {
    if (!this.ready || !isCibalDoc(doc)) return;
    this.sendNotification('textDocument/didSave', {
      textDocument: { uri: doc.uri.toString() }
    });
  }

  didClose(doc) {
    if (!this.ready || !isCibalDoc(doc)) return;
    const uri = doc.uri.toString();
    this.docVersions.delete(uri);
    this.sendNotification('textDocument/didClose', {
      textDocument: { uri }
    });
  }

  dispose() {
    this.disposed = true;
    this._rejectAll(new Error('LSP client disposed'));
    if (this.proc) {
      try {
        this._sendRaw({ jsonrpc: '2.0', id: this.nextId++, method: 'shutdown', params: null });
        this._sendRaw({ jsonrpc: '2.0', method: 'exit', params: null });
      } catch (_err) {
        // ignore shutdown errors
      }
      const p = this.proc;
      this.proc = null;
      setTimeout(() => {
        try {
          p.kill();
        } catch (_err) {
          // ignore
        }
      }, 200);
    }
  }
}

function isCibalDoc(doc) {
  return doc && doc.uri.scheme === 'file' && (doc.languageId === 'cibal' || doc.fileName.endsWith('.cib'));
}

function ensureLspClient(filePath) {
  const config = vscode.workspace.getConfiguration('cibal');
  if (config.get('enableLsp') === false) return null;
  if (lspClient && !lspClient.disposed && (lspClient.proc || lspClient.ready)) {
    return lspClient;
  }
  const { bin, prefixArgs } = resolveCibalCommand(filePath);
  lspClient = new CibalLspClient(bin, [...prefixArgs, 'lsp']);
  lspClient.start();
  return lspClient;
}

// ── Fallback CLI diagnostics ────────────────────────────────────────────────

function parseDiagnostics(output) {
  const results = [];
  const re = /^.+?:(\d+):(\d+):\s+(error|warning)\[([EW]\d+)\]:\s+(.+)$/gm;
  let m;
  while ((m = re.exec(output)) !== null) {
    const line = Math.max(0, parseInt(m[1], 10) - 1);
    const col = Math.max(0, parseInt(m[2], 10) - 1);
    const severity =
      m[3] === 'warning'
        ? vscode.DiagnosticSeverity.Warning
        : vscode.DiagnosticSeverity.Error;
    const code = m[4];
    const message = m[5];
    const range = new vscode.Range(line, col, line, col + 1);
    const diag = new vscode.Diagnostic(range, message, severity);
    diag.code = code;
    diag.source = 'cibal';
    results.push(diag);
  }
  return results;
}

function checkDocument(doc) {
  if (!isCibalDoc(doc) || !diagCollection) return;
  const client = ensureLspClient(doc.fileName);
  if (client && client.ready) {
    client.didSave(doc);
    return;
  }

  const { bin, prefixArgs } = resolveCibalCommand(doc.fileName);
  const args = [...prefixArgs, 'check', doc.fileName];
  execFile(bin, args, { timeout: 10000 }, (_err, stdout, stderr) => {
    const text = `${stdout || ''}\n${stderr || ''}`;
    const diags = parseDiagnostics(text);
    diagCollection.set(doc.uri, diags);
  });
}

function getTerminal() {
  if (runTerminal && runTerminal.exitStatus === undefined) {
    return runTerminal;
  }
  runTerminal = vscode.window.createTerminal('Cibal Run');
  return runTerminal;
}

function quote(p) {
  return `"${p.replace(/"/g, '\\"')}"`;
}

async function runCurrentCibalFile() {
  const editor = vscode.window.activeTextEditor;
  if (!editor) {
    vscode.window.showErrorMessage('No active editor found.');
    return;
  }
  const doc = editor.document;
  if (doc.languageId !== 'cibal' && !doc.fileName.endsWith('.cib')) {
    vscode.window.showErrorMessage('Open a .cib file to run it.');
    return;
  }
  if (doc.isDirty) {
    await doc.save();
  }
  checkDocument(doc);

  const { bin, prefixArgs } = resolveCibalCommand(doc.fileName);
  const fullCmd = [quote(bin), ...prefixArgs.map(quote), 'run', quote(doc.fileName)].join(' ');
  const term = getTerminal();
  term.show(true);
  term.sendText(`${fullCmd}; echo "[Cibal exit code: $?]"`);
}

async function checkCurrentCibalFile() {
  const editor = vscode.window.activeTextEditor;
  if (!editor) return;
  const doc = editor.document;
  if (doc.isDirty) {
    await doc.save();
  }
  checkDocument(doc);
}

async function testCurrentCibalFile() {
  const editor = vscode.window.activeTextEditor;
  if (!editor) return;
  const doc = editor.document;
  if (doc.languageId !== 'cibal' && !doc.fileName.endsWith('.cib')) return;
  if (doc.isDirty) {
    await doc.save();
  }
  checkDocument(doc);

  const { bin, prefixArgs } = resolveCibalCommand(doc.fileName);
  const fullCmd = [quote(bin), ...prefixArgs.map(quote), 'test', quote(doc.fileName)].join(' ');
  const term = getTerminal();
  term.show(true);
  term.sendText(`${fullCmd}; echo "[Cibal test exit code: $?]"`);
}

async function formatCurrentCibalFile() {
  const editor = vscode.window.activeTextEditor;
  if (!editor) return;
  const doc = editor.document;
  if (doc.languageId !== 'cibal' && !doc.fileName.endsWith('.cib')) return;
  if (doc.isDirty) {
    await doc.save();
  }
  const { bin, prefixArgs } = resolveCibalCommand(doc.fileName);
  const args = [...prefixArgs, 'fmt', doc.fileName];
  execFile(bin, args, { timeout: 10000 }, (err, _stdout, stderr) => {
    if (err) {
      vscode.window.showErrorMessage(`Cibal format failed: ${stderr || err.message}`);
    }
  });
}

function lspCompletionKind(k) {
  switch (k) {
    case 3:
      return vscode.CompletionItemKind.Function;
    case 7:
      return vscode.CompletionItemKind.Class;
    case 8:
      return vscode.CompletionItemKind.Interface;
    case 13:
      return vscode.CompletionItemKind.Enum;
    case 14:
      return vscode.CompletionItemKind.Keyword;
    case 21:
      return vscode.CompletionItemKind.Constant;
    case 22:
      return vscode.CompletionItemKind.Struct;
    default:
      return vscode.CompletionItemKind.Text;
  }
}

function activate(context) {
  diagCollection = vscode.languages.createDiagnosticCollection('cibal');
  context.subscriptions.push(diagCollection);

  const initialFile = vscode.window.activeTextEditor
    ? vscode.window.activeTextEditor.document.fileName
    : null;
  ensureLspClient(initialFile);

  const selector = { language: 'cibal', scheme: 'file' };

  context.subscriptions.push(
    vscode.commands.registerCommand('cibal.run', runCurrentCibalFile),
    vscode.commands.registerCommand('cibal.check', checkCurrentCibalFile),
    vscode.commands.registerCommand('cibal.test', testCurrentCibalFile),
    vscode.commands.registerCommand('cibal.fmt', formatCurrentCibalFile),
    vscode.languages.registerHoverProvider(selector, {
      async provideHover(doc, position) {
        const client = ensureLspClient(doc.fileName);
        if (!client || !client.ready) return null;
        try {
          const res = await client.sendRequest('textDocument/hover', {
            textDocument: { uri: doc.uri.toString() },
            position: { line: position.line, character: position.character }
          });
          if (!res || !res.contents) return null;
          const val = typeof res.contents === 'string' ? res.contents : res.contents.value;
          return new vscode.Hover(new vscode.MarkdownString(val));
        } catch (_err) {
          return null;
        }
      }
    }),
    vscode.languages.registerDefinitionProvider(selector, {
      async provideDefinition(doc, position) {
        const client = ensureLspClient(doc.fileName);
        if (!client || !client.ready) return null;
        try {
          const res = await client.sendRequest('textDocument/definition', {
            textDocument: { uri: doc.uri.toString() },
            position: { line: position.line, character: position.character }
          });
          if (!res || !res.uri || !res.range) return null;
          const uri = vscode.Uri.parse(res.uri);
          const range = new vscode.Range(
            res.range.start.line,
            res.range.start.character,
            res.range.end.line,
            res.range.end.character
          );
          return new vscode.Location(uri, range);
        } catch (_err) {
          return null;
        }
      }
    }),
    vscode.languages.registerCompletionItemProvider(
      selector,
      {
        async provideCompletionItems(doc, position) {
          const client = ensureLspClient(doc.fileName);
          if (!client || !client.ready) return [];
          try {
            const res = await client.sendRequest('textDocument/completion', {
              textDocument: { uri: doc.uri.toString() },
              position: { line: position.line, character: position.character }
            });
            if (!Array.isArray(res)) return [];
            return res.map((it) => {
              const ci = new vscode.CompletionItem(it.label, lspCompletionKind(it.kind));
              if (it.detail) ci.detail = it.detail;
              return ci;
            });
          } catch (_err) {
            return [];
          }
        }
      },
      '.',
      '@'
    ),
    vscode.languages.registerDocumentFormattingEditProvider(selector, {
      async provideDocumentFormattingEdits(doc) {
        const client = ensureLspClient(doc.fileName);
        if (!client || !client.ready) return [];
        try {
          const res = await client.sendRequest('textDocument/formatting', {
            textDocument: { uri: doc.uri.toString() },
            options: { tabSize: 4, insertSpaces: true }
          });
          if (!Array.isArray(res)) return [];
          return res.map((e) => {
            const range = new vscode.Range(
              e.range.start.line,
              e.range.start.character,
              e.range.end.line,
              e.range.end.character
            );
            return vscode.TextEdit.replace(range, e.newText);
          });
        } catch (_err) {
          return [];
        }
      }
    }),
    vscode.workspace.onDidOpenTextDocument((doc) => {
      if (!isCibalDoc(doc)) return;
      const client = ensureLspClient(doc.fileName);
      if (client && client.ready) {
        client.didOpen(doc);
      } else {
        checkDocument(doc);
      }
    }),
    vscode.workspace.onDidChangeTextDocument((ev) => {
      if (!isCibalDoc(ev.document)) return;
      const client = ensureLspClient(ev.document.fileName);
      if (client && client.ready) {
        client.didChange(ev.document);
      }
    }),
    vscode.workspace.onDidSaveTextDocument(checkDocument),
    vscode.workspace.onDidCloseTextDocument((doc) => {
      if (lspClient && lspClient.ready) {
        lspClient.didClose(doc);
      }
      if (diagCollection) diagCollection.delete(doc.uri);
    }),
    vscode.window.onDidChangeActiveTextEditor((editor) => {
      if (editor && isCibalDoc(editor.document)) {
        const client = ensureLspClient(editor.document.fileName);
        if (client && client.ready) {
          client.didOpen(editor.document);
        } else {
          checkDocument(editor.document);
        }
      }
    }),
    vscode.window.onDidCloseTerminal((t) => {
      if (t === runTerminal) runTerminal = null;
    })
  );

  if (vscode.window.activeTextEditor) {
    checkDocument(vscode.window.activeTextEditor.document);
  }
}

function deactivate() {
  if (lspClient) {
    lspClient.dispose();
    lspClient = null;
  }
  if (diagCollection) {
    diagCollection.dispose();
    diagCollection = null;
  }
}

module.exports = { activate, deactivate };

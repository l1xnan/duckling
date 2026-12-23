import { spawn } from 'node:child_process';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const BUNDLED_CONFIG = 'src-tauri/tauri.bundled.conf.json';

export function argsRequestDuckdbBundled(args) {
  const tokens = [];
  for (let i = 0; i < args.length; i++) {
    const arg = args[i];
    if (arg === '--') {
      tokens.push(...args.slice(i + 1));
      break;
    }
    tokens.push(arg);
  }

  for (let i = 0; i < tokens.length; i++) {
    const arg = tokens[i];
    let value = null;
    if (arg === '--features' || arg === '-F') {
      value = tokens[i + 1] ?? '';
    } else if (arg.startsWith('--features=')) {
      value = arg.slice('--features='.length);
    } else if (arg.startsWith('-F=')) {
      value = arg.slice('-F='.length);
    }
    if (
      value &&
      value
        .split(/[,\s]+/)
        .filter(Boolean)
        .includes('duckdb-bundled')
    ) {
      return true;
    }
  }
  return false;
}

export function withBundledDuckdbConfig(args) {
  if (!argsRequestDuckdbBundled(args)) {
    return args;
  }
  if (args.some((arg) => arg.replaceAll('\\', '/').endsWith('tauri.bundled.conf.json'))) {
    return args;
  }
  return [...args, '--config', BUNDLED_CONFIG];
}

function run() {
  const args = withBundledDuckdbConfig(process.argv.slice(2));
  const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
  const bin = path.join(root, 'node_modules', '.bin', process.platform === 'win32' ? 'tauri.cmd' : 'tauri');
  const child = spawn(bin, args, { stdio: 'inherit' });
  child.on('exit', (code, signal) => {
    if (signal) {
      process.kill(process.pid, signal);
      return;
    }
    process.exit(code ?? 1);
  });
}

const entry = process.argv[1] ? path.resolve(process.argv[1]) : '';
if (entry === fileURLToPath(import.meta.url)) {
  run();
}

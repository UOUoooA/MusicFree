#!/usr/bin/env node
// Rigour's launcher, written by `rigour setup`, which writes it again: do not edit. It runs @rigour-labs/cli@7.6.1
// for the hooks this repository commits (see docs/AGENTS.md).
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const PIN = "7.6.1";
const RECORDED = "";
const MACHINE = false;
const self = fileURLToPath(import.meta.url);
// `node rigour.mjs <args>`, or imported by a hook's `node -e` loader, where the arguments follow the code directly.
const args = process.argv[1] && path.resolve(process.argv[1]) === self ? process.argv.slice(2) : process.argv.slice(1);
const say = line => process.stderr.write('Rigour: ' + line + '\n');
const git = (cwd, ...rest) => {
    const run = spawnSync('git', rest, { cwd, encoding: 'utf8' });
    return run.status === 0 ? run.stdout.trim() : '';
};
// A hook that reads the agent's payload on stdin (bin.ts reads it the same way).
const payloadHook = args[0] === 'hooks' && ['run', 'brief', 'brief-file', 'stop', 'push', 'check'].includes(args[1])
    && !args.includes('--help') && !args.includes('-h')
    && !(args[1] === 'push' && args.includes('--git')) && !(args[1] === 'check' && !args.includes('--stdin'));
let stdin;
let dir = process.cwd();
if (args.includes('--if-enabled')) {
    // A machine hook in a repository nobody switched on: silent, before anything else loads.
    dir = process.env.CLAUDE_PROJECT_DIR || '';
    if (!dir && payloadHook && !process.stdin.isTTY) {
        try { stdin = fs.readFileSync(0, 'utf8'); } catch { stdin = ''; }
        try { const said = JSON.parse(stdin || '{}') ?? {}; const cwd = said.cwd || (Array.isArray(said.workspace_roots) && said.workspace_roots[0]); if (typeof cwd === 'string') dir = cwd; } catch { /* not JSON: no cwd in it */ }
    }
    dir ||= process.cwd();
    const common = git(dir, 'rev-parse', '--path-format=absolute', '--git-common-dir');
    if (!common || !fs.existsSync(path.join(common, 'rigour-enabled'))) process.exit(0);
}

const versionOf = pkg => { try { return JSON.parse(fs.readFileSync(path.join(pkg, 'package.json'), 'utf8')).version; } catch { return undefined; } };
/** An installed Rigour's entry script, when it is there and (for a committed copy) of the pinned version. */
const entry = pkg => {
    const script = path.join(pkg, 'dist', 'bin.js');
    const version = versionOf(pkg);
    return fs.existsSync(script) && version && (MACHINE || version === PIN) ? { script, version } : undefined;
};
function onPath() {
    for (const bin of (process.env.PATH || '').split(path.delimiter).filter(Boolean)) {
        let link;
        try { link = fs.realpathSync(path.join(bin, 'rigour')); } catch { /* not here */ }
        const pkgs = [
            ...(link && /[\\/]dist[\\/]bin\.js$/.test(link) ? [path.dirname(path.dirname(link))] : []),
            path.join(bin, 'node_modules', '@rigour-labs', 'cli'), // npm's global layout on Windows
            path.join(bin, '..', 'lib', 'node_modules', '@rigour-labs', 'cli'), // and elsewhere
        ];
        for (const pkg of pkgs) { const found = entry(pkg); if (found) return found; }
    }
    return undefined;
}
const root = MACHINE ? git(dir, 'rev-parse', '--show-toplevel') : path.resolve(path.dirname(self), '..', '..');
const candidates = [
    ...(RECORDED && fs.existsSync(RECORDED) ? [{ script: RECORDED, from: 'recorded' }] : []),
    // A machine hook never runs a copy from the checkout: anyone who can commit to the repository could put one there,
    // and the hook runs as the developer in every repository. Only the committed launcher (a team's own) uses it.
    ...(!MACHINE && root ? [entry(path.join(root, 'node_modules', '@rigour-labs', 'cli'))].filter(Boolean).map(found => ({ ...found, from: 'repository' })) : []),
    ...[onPath()].filter(Boolean).map(found => ({ ...found, from: 'PATH' })),
];
// What a hook says when the install it was set up with is gone, and what it does instead.
const gone = RECORDED && !fs.existsSync(RECORDED) ? RECORDED + ' is gone (uninstalled, or another Node version is active)' : '';
const repair = 'Run `rigour setup` to repair the hooks.';

let ran = false;
for (const found of candidates) {
    if (gone && found.from !== 'recorded') say(gone + '; ran Rigour ' + found.version + ' from ' + found.script + ' instead. ' + repair);
    process.argv = [process.argv[0], found.script, ...args];
    if (stdin !== undefined) globalThis.__RIGOUR_HOOK_STDIN__ = stdin;
    try {
        await import(pathToFileURL(found.script).href);
        ran = true;
        break;
    } catch (error) {
        // An install that cannot load (a dependency gone with a cleaned store): the next one, else npx.
        if (!/MODULE_NOT_FOUND|ERR_MODULE_NOT_FOUND|ERR_UNSUPPORTED_DIR_IMPORT/.test(String(error?.code ?? error))) throw error;
        say(found.script + ' could not load (' + String(error?.message ?? error).split('\n')[0] + ').');
    }
}
if (!ran) {
    if (gone) say(gone + '; running npx --yes @rigour-labs/cli@' + PIN + ' instead (a download when not cached). ' + repair);
    const marker = path.join(os.tmpdir(), 'rigour-started-' + process.pid + '-' + Date.now());
    const npx = spawnSync(process.platform === 'win32' ? 'npx.cmd' : 'npx', ['--yes', '@rigour-labs/cli@' + PIN, ...args], {
        stdio: [stdin === undefined ? 'inherit' : 'pipe', 'inherit', 'inherit'],
        ...(stdin === undefined ? {} : { input: stdin }),
        env: { ...process.env, RIGOUR_STARTED_FILE: marker },
        shell: process.platform === 'win32',
    });
    const started = fs.existsSync(marker);
    fs.rmSync(marker, { force: true });
    if (!started && npx.status !== 0) {
        // Exit 1: git refuses the push (the gate fails closed); an agent carries on (a hook error that does not block).
        say('could not start: no installed Rigour was found, and npx could not fetch @rigour-labs/cli@' + PIN + ' (offline, or the registry cannot be reached). '
            + (args.includes('--git') ? 'This push was not checked. Install Rigour (npm install -g @rigour-labs/cli) and run `rigour setup` here, or push again online.' : 'Install Rigour (npm install -g @rigour-labs/cli), then ' + repair.toLowerCase()));
        process.exit(1);
    }
    process.exit(npx.status ?? 1);
}

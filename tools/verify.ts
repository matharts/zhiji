#!/usr/bin/env node
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { HELP, parseArguments } from './checks/arguments.ts';
import { verifyGpu } from './checks/gpu.ts';
import { verifyNative } from './checks/native.ts';
import { verifyResources } from './checks/resources.ts';
import { verifyRust } from './checks/rust.ts';
import { verifyTypes } from './checks/types.ts';
import { verifyUpdates } from './checks/updates.ts';
import { verifyWebsite, verifyWebsiteBrowser } from './checks/website.ts';
import { runCli } from './cli.ts';

/** 先核验公共资源，再在隔离配置目录中执行对应检查并清理临时环境。 */
function main(): void {
  const args = process.argv.slice(2);
  if (args.length === 1 && args[0] === '--help') {
    console.log(HELP);
    return;
  }
  const options = parseArguments(args);
  const { mode, offline } = options;
  if (mode === 'types') return verifyTypes();
  if (mode === 'website') return verifyWebsite(offline);
  if (mode === 'website-browser') return verifyWebsiteBrowser(offline);
  verifyResources();
  if (mode === 'resources') return;
  const directory = mkdtempSync(join(tmpdir(), 'zhiji-check-'));
  const env = { ...process.env, ZHIJI_CONFIG_DIR: directory };
  try {
    if (options.mode === 'native') verifyNative(env, directory, options.appBundle, options.nativeScenario);
    else if (mode === 'rust' || mode === 'rust-platform') verifyRust(env, offline, mode === 'rust');
    else if (mode === 'gpu') verifyGpu(env, offline);
    else verifyUpdates(env, offline);
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
}

runCli(main, import.meta.main);

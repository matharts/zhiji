import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import test from 'node:test';
import { buildValidationExecutable } from './evaluate.ts';

test('calendar evaluation executes the current Cargo artifact even with a stale default binary', t => {
  const temporary = mkdtempSync(join(tmpdir(), 'zhiji-calendar-artifact-'));
  t.after(() => rmSync(temporary, { recursive: true, force: true }));
  const directory = realpathSync(temporary);
  const manifest = join(directory, 'Cargo.toml');
  const source = join(directory, 'src', 'main.rs');
  const crate = 'zhiji-calendar-validation';
  const binary = process.platform === 'win32' ? crate + '.exe' : crate;

  mkdirSync(dirname(source));
  writeFileSync(manifest, '[package]\nname = "zhiji-calendar-validation"\nversion = "0.0.0"\nedition = "2024"\n');
  writeFileSync(join(directory, 'Cargo.lock'), 'version = 4\n\n[[package]]\nname = "zhiji-calendar-validation"\nversion = "0.0.0"\n');
  writeFileSync(source, 'fn main() { println!("initial build"); }\n');

  const env: NodeJS.ProcessEnv = { ...process.env, CARGO_HOME: join(directory, 'cargo-home') };
  delete env.CARGO_TARGET_DIR;
  delete env.CARGO_BUILD_TARGET_DIR;
  delete env.CARGO_BUILD_TARGET;
  const initial = buildValidationExecutable(manifest, directory, env);
  assert.equal(realpathSync(initial), join(directory, 'target', 'release', binary));
  assert.equal(execFileSync(initial, { encoding: 'utf8' }).trim(), 'initial build');

  writeFileSync(source, 'fn main() { println!("current build"); }\n');
  const custom = buildValidationExecutable(manifest, directory, { ...env, CARGO_TARGET_DIR: 'custom target' });
  assert.equal(realpathSync(custom), join(directory, 'custom target', 'release', binary));
  assert.equal(execFileSync(custom, { encoding: 'utf8' }).trim(), 'current build');
  assert.equal(execFileSync(initial, { encoding: 'utf8' }).trim(), 'initial build');
});

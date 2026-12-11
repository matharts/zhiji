import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync, symlinkSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import test from 'node:test';
import { parseArguments } from '../tools/checks/arguments.ts';
import { root, selected } from '../tools/checks/context.ts';

test('检查入口在不运行任何检查的情况下列出可用模式', () => {
  const help = execFileSync(process.execPath, ['tools/verify.ts', '--help'], { cwd: root, encoding: 'utf8' });
  const commands = help.split('\n').flatMap(line => /^ {2}([a-z][a-z-]+) +\S/u.exec(line)?.[1] ?? []);
  assert.ok(['rust', 'website', 'website-browser'].every(mode => commands.includes(mode)));
  for (const command of commands) assert.equal(parseArguments([command]).mode, command);
});

test('绝对路径、相对路径和符号链接执行同一个检查入口', t => {
  const directory = mkdtempSync(join(tmpdir(), 'zhiji-cli-'));
  t.after(() => rmSync(directory, { recursive: true, force: true }));

  const entry = join(root, 'tools', 'verify.ts');
  const checkout = join(directory, 'checkout');
  symlinkSync(root, checkout, process.platform === 'win32' ? 'junction' : 'dir');
  const entries = ['tools/verify.ts', join(checkout, 'tools', 'verify.ts')];
  if (process.platform !== 'win32') {
    const linkedFile = join(directory, 'verify.ts');
    symlinkSync(entry, linkedFile, 'file');
    entries.push(linkedFile);
  }

  const options = { cwd: root, encoding: 'utf8' as const };
  const expected = execFileSync(process.execPath, [entry, '--help'], options);
  for (const path of entries) {
    assert.equal(execFileSync(process.execPath, [path, '--help'], options), expected, path);
  }
});

test('导入检查入口时即使参数指向脚本也不执行命令', () => {
  const entry = pathToFileURL(join(root, 'tools', 'verify.ts')).href;
  const program = `await import(${JSON.stringify(entry)}); console.log('imported');`;
  const output = execFileSync(process.execPath, [
    '--input-type=module', '--eval', program, '--', 'tools/verify.ts', '--help',
  ], { cwd: root, encoding: 'utf8' });
  assert.equal(output.trim(), 'imported');
});

test('检查参数只接受一个模式及完整的可选值', () => {
  assert.deepEqual(parseArguments(['rust']), { mode: 'rust', offline: false });
  assert.deepEqual(parseArguments(['website']), { mode: 'website', offline: false });
  assert.deepEqual(parseArguments(['website-browser', '--offline']), { mode: 'website-browser', offline: true });
  assert.deepEqual(parseArguments(['--offline', 'native', '--app-bundle', 'target/app']), {
    mode: 'native',
    offline: true,
    appBundle: 'target/app',
  });
  assert.deepEqual(parseArguments(['native', '--app-bundle', 'rust']), { mode: 'native', offline: false, appBundle: 'rust' });
  for (const args of [[], ['rust', 'gpu'], ['rust', '--unknown'], ['native', '--app-bundle']]) {
    assert.throws(() => parseArguments(args), /Usage:/);
  }
});

test('原生检查按场景选择探针，其他模式拒绝该参数', () => {
  for (const name of ['accessibility', 'menu', 'documents', 'file-open', 'all']) {
    assert.deepEqual(parseArguments(['--native-scenario', name, 'native']), {
      mode: 'native',
      offline: false,
      nativeScenario: name,
    });
  }
  for (const args of [
    ['native', '--native-scenario'],
    ['native', '--native-scenario', 'unknown'],
    ['native', '--native-scenario', 'menu', '--native-scenario', 'all'],
    ['rust', '--native-scenario', 'menu'],
  ]) assert.throws(() => parseArguments(args), /Usage:/);
});

test('应用包路径仅供 native 指定一次，选项可位于模式前后', () => {
  for (const args of [
    ['--app-bundle', 'a', 'gpu'],
    ['rust', '--app-bundle', 'b'],
    ['--app-bundle', 'a', 'native', '--app-bundle', 'a'],
    ['native', '--app-bundle', 'a', '--app-bundle', 'b'],
  ]) assert.throws(() => parseArguments(args), /Usage:/);

  assert.deepEqual(parseArguments(['--app-bundle', '包 A.app', '--offline', 'native', '--native-scenario', 'all']), {
    mode: 'native', offline: true, appBundle: '包 A.app', nativeScenario: 'all',
  });
});

test('测试路径失效时在执行前失败', () => {
  let calls = 0;
  assert.throws(() => selected(['cargo', 'test'], {}, true, () => {
    calls += 1;
    return '0 tests, 0 benchmarks\n';
  }), /Unexpected test selection: 0/);
  assert.equal(calls, 1);
});

test('精确检查拒绝多个候选', () => {
  assert.throws(() => selected([], {}, true, () => 'first: test\nsecond: test\n'), /Unexpected test selection: 2/);
});

test('执行结果必须与列举数量一致且全部通过', () => {
  for (const result of [
    'test result: ok. 0 passed; 0 failed; 0 ignored;',
    'test result: ok. 0 passed; 0 failed; 1 ignored;',
    'test result: FAILED. 0 passed; 1 failed; 0 ignored;',
    'test result: ok. 2 passed; 0 failed; 0 ignored;',
    '',
  ]) {
    assert.throws(() => selected([], {}, true, args => args.includes('--list') ? 'signature: test\n' : result), /Executed test count/);
  }
});

test('验签执行保留精确匹配与 ignored 参数并接受 Windows 换行', () => {
  const args = ['cargo', 'test', 'signature', '--', '--ignored', '--exact'];
  const environment = { ZHIJI_CONFIG_DIR: '/isolated' };
  const calls: string[][] = [];
  const count = selected(args, environment, true, (command, env) => {
    assert.equal(env, environment);
    calls.push(command);
    return command.includes('--list')
      ? 'signature: test\r\n\r\n1 test, 0 benchmarks\r\n'
      : 'test result: ok. 1 passed; 0 failed; 0 ignored;\r\n';
  });
  assert.equal(count, 1);
  assert.deepEqual(calls, [[...args, '--list'], args]);
});

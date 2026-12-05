import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { readFileSync, readdirSync } from 'node:fs';
import { dirname, join, relative, resolve, sep } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { verifyRuneRevisions } from '../tools/checks/rune-revisions.ts';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');

/** 枚举明确受约束的生产目录；模块外置的单元测试不在检查范围内。 */
function* sources(directory: string): Generator<string> {
  for (const entry of readdirSync(directory, { withFileTypes: true })) {
    const path = join(directory, entry.name);
    if (entry.isDirectory()) yield* sources(path);
    else if (entry.isFile() && entry.name.endsWith('.rs')) yield path;
  }
}

/** 枚举开发脚本中的遗留 JavaScript 文件；依赖和构建目录不参与检查。 */
function* javascriptSources(directory: string): Generator<string> {
  for (const entry of readdirSync(directory, { withFileTypes: true })) {
    if (entry.isDirectory() && ['node_modules', 'target'].includes(entry.name)) continue;
    const path = join(directory, entry.name);
    if (entry.isDirectory()) yield* javascriptSources(path);
    else if (entry.isFile() && /\.(?:js|mjs|cjs)$/u.test(entry.name)) yield path;
  }
}

test('开发工具与测试只使用 TypeScript 源文件', () => {
  const legacy = ['tools', 'tests'].flatMap(name => [...javascriptSources(join(root, name))]).map(path => relative(root, path));
  assert.deepEqual(legacy, []);
});

test('功能模块不直接引用应用根状态或应用模块路径', () => {
  const paths = ['workspace', 'preferences', 'updates'].flatMap(name => [...sources(join(root, 'src', name))]);
  paths.push(join(root, 'src/diagnostics.rs'));
  assert.ok(paths.length > 0);
  for (const path of paths) {
    const text = readFileSync(path, 'utf8');
    assert.doesNotMatch(text, /\bAppState\b|\b(?:crate|super)\s*::\s*app\b|\b(?:crate|super)\s*::\s*\{[^;]*\bapp\b/, relative(root, path));
  }
});

/** 读取 Cargo 解析的成员路径与直接依赖，离线时也能检查清单。 */
function workspacePackages(): { name: string; manifest_path: string; dependencies: { name: string }[] }[] {
  const result = spawnSync('cargo', ['metadata', '--locked', '--offline', '--no-deps', '--format-version', '1'], {
    cwd: root, encoding: 'utf8', maxBuffer: 8 * 1024 * 1024,
  });
  assert.ifError(result.error);
  assert.equal(result.status, 0, result.stderr);
  return JSON.parse(result.stdout).packages;
}

test('内部计算包与控件包保持独立的直接依赖', () => {
  const packages = workspacePackages();
  const rules = {
    zhiji_core: ['zhiji', 'zhiji_calendar', 'zhiji_ui', 'rune'],
    zhiji_calendar: ['zhiji', 'zhiji_core', 'zhiji_ui', 'rune'],
    zhiji_ui: ['zhiji', 'zhiji_core', 'zhiji_calendar'],
  };
  for (const [name, forbidden] of Object.entries(rules)) {
    const packageInfo = packages.find(item => item.name === name);
    assert.ok(packageInfo, `Missing workspace package: ${name}`);
    for (const dependency of packageInfo.dependencies) {
      assert.ok(!forbidden.includes(dependency.name), `${name} must not depend on ${dependency.name}`);
    }
  }
});

test('Rune 主依赖、补丁及成员清单固定在同一 Git 提交', () => {
  const manifests = new Map(workspacePackages().map(({ manifest_path }) => [
    relative(root, manifest_path).split(sep).join('/'),
    readFileSync(manifest_path, 'utf8'),
  ]));
  verifyRuneRevisions(manifests);
});

test('Rune 检查同时指出补丁漂移和成员依赖缺少 rev 的位置', () => {
  const rev = 'a'.repeat(40);
  const git = 'https://github.com/anomalyco/rune';
  const rootManifest = `[workspace.dependencies]
rune = { git = "${git}", rev = "${rev}" }
[patch.crates-io.naga]
git = "${git}.git"
rev = "${'b'.repeat(40)}"
[patch.crates-io.other]
git = "https://github.com/example/other"
`;
  const linkedManifest = `[target.'cfg(unix)'.dev-dependencies]
renderer = { git = "ssh://git@github.com/anomalyco/rune", branch = "main" }
`;
  const manifests = new Map([['Cargo.toml', rootManifest], ['crates/sample/Cargo.toml', linkedManifest]]);
  assert.throws(() => verifyRuneRevisions(manifests), /Cargo\.toml \[patch\.crates-io\.naga\].*\ncrates\/sample\/Cargo\.toml \[target\.cfg\(unix\)\.dev-dependencies\.renderer\].*\(missing rev\)/u);
});

test('Rust 具名函数和方法附带中文注释', () => {
  const rule = 'tools/checks/rules/rust-comments.yml';
  const args = ['scan', '--rule', rule, '--report-style', 'short'];
  const actual = spawnSync('ast-grep', [...args, 'src', 'crates', 'tests', 'build.rs', 'tools/calendar-validation/src'], {
    cwd: root, encoding: 'utf8',
  });
  assert.ifError(actual.error);
  assert.equal(actual.status, 0, actual.stdout + actual.stderr);

  // 属性和多行注释可用，普通标识符、字符串和前一个方法的注释不能抵消违规。
  const fixture = [
    'trait Sample {',
    '  /* 生命周期由调用方负责。 */',
    '  #[allow(dead_code)]',
    '  fn valid(&self);',
    '  fn missing(&self);',
    '}',
    'fn unrelated() { let message = "中文字符串"; }',
  ].join('\n');
  const probe = spawnSync('ast-grep', [...args, '--stdin'], { cwd: root, encoding: 'utf8', input: fixture });
  assert.ifError(probe.error);
  assert.equal(probe.status, 1, probe.stdout + probe.stderr);
  const findings = probe.stdout + probe.stderr;
  assert.match(findings, /:5:3: error\[rust-named-function-comment\]/);
  assert.match(findings, /:7:1: error\[rust-named-function-comment\]/);
  assert.doesNotMatch(findings, /:4:3: error/);
});

test('内嵌使用帮助提供分平台快捷键表', () => {
  const guide = readFileSync(join(root, 'docs/user-guide.md'), 'utf8');
  const sections = guide.split(/^## /mu).filter(section => /^快捷键\r?\n/u.test(section));
  assert.equal(sections.length, 1);
  const table = sections[0].split(/\r?\n/u).filter(line => line.startsWith('|'));
  assert.match(table[0] ?? '', /^\|\s*操作\s*\|\s*macOS\s*\|\s*Windows \/ Linux\s*\|$/u);
  assert.match(table[1] ?? '', /^\|(?:\s*-{3,}\s*\|){3}$/u);
  assert.ok(table.length > 2, '快捷键表缺少数据行');
  const actions = new Set<string>();
  for (const line of table.slice(2)) {
    const [, action, mac, other, trailing, ...extra] = line.split('|').map(cell => cell.trim());
    assert.ok(action && mac && other && trailing === '' && extra.length === 0, line);
    assert.ok(!actions.has(action), `快捷键表重复操作：${action}`);
    actions.add(action);
  }
});

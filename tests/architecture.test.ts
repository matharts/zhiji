import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join, relative, resolve, sep } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import {
  runeRevision,
  verifyRunePatches,
  verifyRuneRevisions,
  verifyRuneUpstreamPatches,
} from '../tools/checks/rune-revisions.ts';
import { serializeGuide } from '../tools/guide-structure.ts';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');

test('独立保存的历史 v4 草稿保持原始字节', () => {
  const bytes = readFileSync(join(root, 'tests/fixtures/draft/v4-before-validation.ziwei'));
  assert.equal(createHash('sha256').update(bytes).digest('hex'),
    '3c807b8970bd3ed5adf606f1490de008ca54ad00ec5246d2648822a4fef61ea6');
});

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
function workspacePackages(manifest = 'Cargo.toml'): { name: string; manifest_path: string; dependencies: { name: string; req: string }[] }[] {
  const result = spawnSync('cargo', ['metadata', '--manifest-path', manifest, '--locked', '--offline', '--no-deps', '--format-version', '1'], {
    cwd: root, encoding: 'utf8', maxBuffer: 8 * 1024 * 1024,
  });
  assert.ifError(result.error);
  assert.equal(result.status, 0, result.stderr);
  return JSON.parse(result.stdout).packages;
}

test('应用和独立历法验证使用同一精确版本的历法引擎', () => {
  const engine = (manifest: string) => workspacePackages(manifest)
    .find(pkg => pkg.manifest_path === resolve(root, manifest))?.dependencies.find(dep => dep.name === 'tyme4rs')?.req;
  const application = engine('crates/zhiji_calendar/Cargo.toml');
  assert.match(application ?? '', /^=\d+\.\d+\.\d+(?:[-+][\w.+-]+)?$/u);
  assert.equal(engine('tools/calendar-validation/Cargo.toml'), application);
});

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

/** 定位本地 Cargo git 缓存中与固定提交对应的 Rune 根清单。 */
function cachedRuneManifest(rev: string): string | undefined {
  const cargoHome = process.env.CARGO_HOME ?? join(homedir(), '.cargo');
  const checkouts = join(cargoHome, 'git/checkouts');
  if (!existsSync(checkouts)) return undefined;
  const shortRev = rev.slice(0, 7);
  for (const entry of readdirSync(checkouts, { withFileTypes: true })) {
    if (!entry.isDirectory() || !entry.name.startsWith('rune-')) continue;
    const candidate = join(checkouts, entry.name, shortRev, 'Cargo.toml');
    if (existsSync(candidate)) return readFileSync(candidate, 'utf8');
  }
  return undefined;
}

test('Rune 补丁与锁文件来源、许可证目录及上游缓存一致', () => {
  const rootManifest = readFileSync(join(root, 'Cargo.toml'), 'utf8');
  const lockfile = readFileSync(join(root, 'Cargo.lock'), 'utf8');
  const licenseDirectories = readdirSync(join(root, 'packaging/licenses/rune-patches'), { withFileTypes: true })
    .filter(entry => entry.isDirectory())
    .map(entry => entry.name);
  verifyRunePatches(rootManifest, lockfile, licenseDirectories);

  const upstream = cachedRuneManifest(runeRevision(rootManifest));
  if (upstream) {
    verifyRuneUpstreamPatches(rootManifest, upstream, lockfile);
  }
});

test('Rune 补丁清单检查捕获缺许可证、多余目录和上游补丁差异', () => {
  const rev = 'a'.repeat(40);
  const git = 'https://github.com/anomalyco/rune';
  const rootManifest = `[workspace.dependencies]
rune = { git = "${git}", rev = "${rev}" }
[patch.crates-io]
naga = { git = "${git}", rev = "${rev}" }
winit = { git = "${git}", rev = "${rev}" }
`;
  const lockfile = `[[package]]
name = "naga"
version = "30.0.1"
source = "git+${git}?rev=${rev}#${rev}"

[[package]]
name = "winit"
version = "0.30.13"
source = "git+${git}?rev=${rev}#${rev}"

[[package]]
name = "extra"
version = "0.1.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
`;
  assert.throws(
    () => verifyRunePatches(rootManifest, lockfile, ['naga', 'stale']),
    /packaging\/licenses\/rune-patches\/winit is missing.*\npackaging\/licenses\/rune-patches\/stale has no matching/u,
  );
  const registryLock = lockfile.replace(
    `git+${git}?rev=${rev}#${rev}`,
    'registry+https://github.com/rust-lang/crates.io-index',
  );
  assert.throws(
    () => verifyRunePatches(rootManifest, registryLock, ['naga', 'winit']),
    /Cargo\.lock naga uses unexpected source/u,
  );
  const upstreamManifest = `[patch.crates-io]
naga = { path = "vendor/naga" }
extra = { path = "vendor/extra" }
unused = { path = "vendor/unused" }
`;
  assert.throws(
    () => verifyRuneUpstreamPatches(rootManifest, upstreamManifest, lockfile),
    /upstream Rune patches extra.*\nCargo\.toml \[patch\.crates-io\.winit\] is no longer patched/u,
  );
  assert.doesNotThrow(() => verifyRuneUpstreamPatches(
    rootManifest,
    `[patch.crates-io]\nnaga = { path = "vendor/naga" }\nwinit = { path = "vendor/winit" }\nunused = { path = "vendor/unused" }\n`,
    lockfile,
  ));
});

test('内嵌使用帮助结构与源 Markdown 同步', () => {
  const guide = readFileSync(join(root, 'docs/user-guide.md'), 'utf8');
  const generated = readFileSync(join(root, 'docs/user-guide.structure.json'), 'utf8').replaceAll('\r\n', '\n');
  assert.ok(generated === serializeGuide(guide), '使用帮助结构过期，请运行 node tools/guide-structure.ts');
});

const shortcutFixture = [
  '## 快捷键',
  '',
  '<!-- guide-id: shortcuts -->',
  '',
  '使用帮助。',
  '',
  '| 操作 | macOS | Windows / Linux |',
  '| --- | --- | --- |',
  '| 保存 | ⌘ S | Ctrl+S |',
  '',
  '**确认**后写入。',
].join('\n');

test('使用帮助保留显式标识、文档内引用与快捷键表后的说明', () => {
  const source = [
    '# 使用帮助',
    '',
    '开头。',
    '',
    '## 新的**标题**',
    '',
    '<!-- guide-id: start -->',
    '',
    '```md',
    '## 正文中的代码',
    '```',
    '',
    '## 新章节',
    '',
    '[查阅][help]',
    '',
    shortcutFixture,
    '',
    '[help]: /guide/',
  ].join('\n');

  const guide = JSON.parse(serializeGuide(source));
  assert.equal(serializeGuide(source.replaceAll('\n', '\r\n')), serializeGuide(source));
  assert.deepEqual(guide.intro, ['开头。']);
  assert.deepEqual(guide.sections.map(({ id, title }: { id: string; title: string }) => [id, title]), [
    ['start', '新的标题'],
    ['新章节', '新章节'],
    ['shortcuts', '快捷键'],
  ]);
  assert.match(guide.sections[0].body.html, /## 正文中的代码/u);
  assert.match(guide.sections[1].body.html, /<a href="\/guide\/">查阅<\/a>/u);
  assert.deepEqual(guide.sections[2].body.text, ['使用帮助。']);
  assert.match(guide.sections[2].afterTable.html, /<strong>确认<\/strong>后写入。/u);
  assert.deepEqual(guide.shortcuts.rows, [['保存', '⌘ S', 'Ctrl+S']]);
});

test('使用帮助拒绝冲突锚点和录入错误的快捷键', () => {
  const repeated = '## 另一节\n\n<!-- guide-id: shortcuts -->\n\n';
  assert.throws(() => serializeGuide(shortcutFixture + '\n\n' + repeated), /冲突的章节标识/u);
  assert.throws(() => serializeGuide(shortcutFixture.replace('Ctrl+S |', 'Ctrl+S | 额外内容 |')), /需要三列/u);
  assert.throws(() => serializeGuide(shortcutFixture.replace('Ctrl+S |', ' |')), /每行需要操作和两个平台值/u);
  const duplicate = shortcutFixture.replace('| 保存 | ⌘ S | Ctrl+S |', '| 保存 | ⌘ S | Ctrl+S |\n| 保存 | A | B |');
  assert.throws(() => serializeGuide(duplicate), /重复操作/u);
});
